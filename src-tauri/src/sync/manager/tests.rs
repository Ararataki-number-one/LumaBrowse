use super::*;
use crate::sync::node::RpcRequest;

#[test]
fn qr_svg_renders_valid_vector_markup() -> SyncResult<()> {
    let svg = render_qr_svg("lumapocket://pair/v2?node=abc&code=12345678901234567890123456789012")?;
    assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
    assert!(svg.contains("<svg") && svg.contains("</svg>"));
    assert!(svg.contains("<path"));
    Ok(())
}

#[tokio::test]
async fn cancelled_start_and_pair_release_their_slots() {
    let manager = SyncManager::new();
    manager.starting.store(true, Ordering::Release);
    let startup = Starting(&manager.starting);
    drop(startup);
    assert!(!manager.starting.load(Ordering::Acquire));

    let hook = manager.build_interactive_pair_hook(None);
    let request = PendingPairRequest {
        remote_node_id: iroh::SecretKey::generate().public(),
        name: "local-test".to_owned(),
        platform: "test".to_owned(),
    };
    let mut waiting = hook(request.clone());
    assert!(futures_util::poll!(&mut waiting).is_pending());
    assert_eq!(manager.list_pending_pair_requests().len(), 1);
    drop(waiting);
    assert!(manager.list_pending_pair_requests().is_empty());
    let mut pending = hook(request);
    assert!(futures_util::poll!(&mut pending).is_pending());
    manager.stop().await;
    assert!(!pending.await);
    assert!(manager.list_pending_pair_requests().is_empty());
}

#[tokio::test]
async fn dormant_desktop_callbacks_do_not_keep_app_state_alive() -> SyncResult<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root)?;
    let state = AppState::init(root.clone(), root.clone())?;
    let owner = Arc::downgrade(&state);
    let rpc = desktop_rpc_handler(&state, None);
    let tunnel = ProxyTunnelService::for_desktop(&state, state.sync.proxy_pool.clone());
    drop(state);
    tokio::time::timeout(Duration::from_secs(3), async {
        while owner.strong_count() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    let result = rpc(
        iroh::SecretKey::generate().public(),
        RpcRequest {
            id: "local".into(),
            method: "env.list".into(),
            params: json!({}),
        },
    )
    .await
    .ok_or("missing response")?;
    assert_eq!(
        result.error.ok_or("expected closed owner")?.code,
        "unavailable"
    );
    drop(tunnel);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
