use super::{emitter::SyncEventEmitter, node::SyncResult};
use crate::core::RecoverLock;
use crate::updater::{build_updater_http_client, extract_update_zip_safe, sha256_file};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
    env, fs,
    net::{IpAddr, TcpStream},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

const APOLLO: &str = "https://github.com/ClassicOldSong/Apollo/releases/latest";
const ARTEMIS: &str = "https://github.com/ClassicOldSong/moonlight-android/releases/latest";
const MOONLIGHT: &str = "https://github.com/moonlight-stream/moonlight-android/releases/latest";
const UI: &str = "https://localhost:47990";
const RELEASE: &str = "https://api.github.com/repos/Genymobile/scrcpy/releases/latest";

#[derive(Default)]
pub struct MockApolloConfig;
#[derive(Default)]
pub struct Companions {
    pub mock_apollo: Mutex<Option<MockApolloConfig>>,
    pub recent: Mutex<VecDeque<Value>>,
    pub install: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub(crate) install_gate: crate::core::transaction::Gate,
}
fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}
fn network_endpoint(
    name: &str,
    ip: std::net::Ipv4Addr,
) -> Option<(u8, &'static str, &'static str, String)> {
    let n = name.to_ascii_lowercase();
    let oct = ip.octets();
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || matches!(oct, [198, 18..=19, _, _])
        || ["clash", "mihomo", "meta", "sing-box"]
            .iter()
            .any(|s| n.contains(s))
    {
        return None;
    }
    let (priority, kind, label) = if n.contains("zerotier") {
        (3, "zerotier", "ZeroTier 异地 5G 直连")
    } else if n.contains("tailscale") || matches!(oct, [100, 64..=127, _, _]) {
        (2, "tailscale", "Tailscale 异地 5G 直连")
    } else if n.contains("wireguard") || n.split_whitespace().any(|s| s.starts_with("wg")) {
        (4, "wireguard", "WireGuard 异地 5G 直连")
    } else if ip.is_private() {
        (1, "lan", "局域网直连")
    } else {
        return None;
    };
    Some((priority, kind, label, ip.to_string()))
}
impl Companions {
    pub fn apollo(&self) -> Value {
        let mock = self.mock_apollo.lock().or_recover().is_some();
        let roots: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
            .collect();
        let apollo =
            mock || roots.iter().any(|r| {
                ["Apollo/apollo.exe", "Apollo/sunshine.exe"]
                    .iter()
                    .any(|n| r.join(n).is_file())
            }) || on_path("apollo.exe").is_some()
                || on_path("sunshine.exe")
                    .is_some_and(|p| p.to_string_lossy().to_lowercase().contains("apollo"));
        let sunshine = roots
            .iter()
            .any(|r| r.join("Sunshine/sunshine.exe").is_file())
            || on_path("sunshine.exe").is_some();
        let running = mock
            || std::thread::scope(|s| {
                let probes = [47984, 47989, 47990].map(|port| {
                    s.spawn(move || {
                        TcpStream::connect_timeout(
                            &([127, 0, 0, 1], port).into(),
                            Duration::from_millis(250),
                        )
                        .is_ok()
                    })
                });
                probes.into_iter().any(|p| p.join().unwrap_or(false))
            });
        let mut rows = BTreeSet::new();
        if mock {
            for (n, address) in [
                ("wg0", [10, 2, 0, 1]),
                ("Tailscale", [100, 88, 12, 34]),
                ("ZeroTier", [172, 24, 10, 7]),
                ("Clash Meta", [198, 18, 0, 5]),
                ("Mihomo", [10, 3, 0, 1]),
                ("LAN", [192, 168, 1, 20]),
            ] {
                rows.extend(network_endpoint(n, address.into()));
            }
        } else {
            for a in ipconfig::get_adapters().unwrap_or_default() {
                if a.oper_status() != ipconfig::OperStatus::IfOperStatusUp {
                    continue;
                }
                let name = format!(
                    "{} {} {}",
                    a.adapter_name(),
                    a.description(),
                    a.friendly_name()
                );
                for ip in a.ip_addresses() {
                    if let IpAddr::V4(v) = ip {
                        rows.extend(network_endpoint(&name, *v));
                    }
                }
            }
        }
        let endpoints:Vec<_>=rows.iter().map(|(priority,kind,label,address)|json!({"priority":priority,"kind":kind,"label":label,"address":address})).collect();
        let addresses: Vec<_> = rows.into_iter().map(|(_, _, _, ip)| ip).collect();
        json!({"installed":apollo||sunshine,"running":running,"serviceName":if !apollo&&sunshine{"Sunshine"}else{"Apollo"},"version":if mock{"0.4.6-mock"}else{""},"hostAddresses":addresses,"networkEndpoints":endpoints,"httpsPort":47984,"httpPort":47989,"webUiUrl":UI,"virtualDisplayRecommended":true,"downloadUrl":APOLLO,"artemisDownloadUrl":ARTEMIS,"moonlightDownloadUrl":MOONLIGHT,"apps":[{"name":"Virtual Desktop","virtualDisplay":true},{"name":"LumaBrowse","virtualDisplay":true}],"guidance":"安装 Apollo 后启用虚拟屏（SudoVDA），手机端用 Artemis / Moonlight 即可熄屏远控电脑桌面"})
    }
}
pub fn open_url(url: &str) -> SyncResult<()> {
    if ![APOLLO, ARTEMIS, MOONLIGHT, UI].contains(&url) || background() {
        return Err("无法打开该地址".into());
    }
    use std::os::windows::process::CommandExt;
    std::process::Command::new(
        env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or("系统目录不可用")?
            .join("explorer.exe"),
    )
    .arg(url)
    .creation_flags(0x0800_0000)
    .spawn()?;
    Ok(())
}
fn background() -> bool {
    env::var("LUMA_TEST_BACKGROUND").as_deref() == Ok("1")
}
fn tool(root: &Path, name: &str) -> SyncResult<Command> {
    let local = root.join("tools/scrcpy").join(name);
    let mut cmd = Command::new(if local.is_file() {
        local
    } else {
        on_path(name).ok_or("请先安装 scrcpy 和 adb")?
    });
    cmd.creation_flags(0x0800_0000).stdin(Stdio::null());
    Ok(cmd)
}
async fn output(root: &Path, name: &str, args: &[&str]) -> SyncResult<String> {
    let out = timeout(
        Duration::from_secs(if args == ["--version"] || args == ["version"] {
            3
        } else {
            12
        }),
        super::bounded::output(tool(root, name)?.args(args), 1024 * 1024),
    )
    .await??;
    if !out.status.success() {
        return Err("命令执行失败".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
async fn version(root: &Path, name: &str) -> String {
    let out = match output(root, name, &["--version"]).await {
        Ok(out) => out,
        Err(_) if name == "adb.exe" => output(root, name, &["version"]).await.unwrap_or_default(),
        Err(_) => String::new(),
    };
    out.lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .find(|t| {
            t.starts_with(|c: char| c.is_ascii_digit())
                && t.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        })
        .unwrap_or("")
        .into()
}
pub async fn status(root: &Path) -> Value {
    let (scrcpy, adb) = tokio::join!(version(root, "scrcpy.exe"), version(root, "adb.exe"));
    json!({"installed":!scrcpy.is_empty(),"version":scrcpy,"adbInstalled":!adb.is_empty(),"adbVersion":adb})
}
fn serial_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
}
fn devices(raw: &str) -> Vec<Value> {
    raw.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let serial = fields.next()?;
            let state = fields.next()?;
            if !serial_ok(serial) || !matches!(state, "device" | "offline" | "unauthorized") {
                return None;
            }
            let model = fields
                .find_map(|s| s.strip_prefix("model:"))
                .filter(|s| serial_ok(s))
                .unwrap_or("");
            let wireless = serial.contains(':') || serial.contains("_adb-tls-");
            Some(json!({
               "serial":serial, "state":state, "model":model,
               "transport":if wireless{"wireless"}else{"usb"}
            }))
        })
        .collect()
}
pub async fn list(root: &Path) -> SyncResult<Vec<Value>> {
    Ok(devices(&output(root, "adb.exe", &["devices", "-l"]).await?))
}
fn wireless(s: &str) -> bool {
    s.split_once(':').is_some_and(|(h, p)| {
        !h.is_empty()
            && h.len() <= 253
            && h.split('.').all(|l| {
                !l.is_empty()
                    && l.len() <= 63
                    && !l.starts_with('-')
                    && !l.ends_with('-')
                    && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            && p.bytes().all(|c| c.is_ascii_digit())
            && p.parse::<u16>().is_ok_and(|n| n > 0)
    })
}
pub async fn connect(root: &Path, host: &str) -> SyncResult<()> {
    if !wireless(host) {
        return Err("无线地址格式错误".into());
    }
    let s = output(root, "adb.exe", &["connect", host]).await?;
    if !s.starts_with("connected to ") && !s.starts_with("already connected to ") {
        return Err("连接失败".into());
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchInput {
    serial: Option<String>,
    max_size: Option<u16>,
    bit_rate: Option<String>,
    turn_screen_off: Option<bool>,
    stay_awake: Option<bool>,
}
pub fn launch(root: &Path, i: LaunchInput) -> SyncResult<()> {
    let mut cmd = tool(root, "scrcpy.exe")?;
    if let Some(s) = i.serial {
        if !serial_ok(&s) {
            return Err("设备编号无效".into());
        }
        cmd.arg("--serial").arg(s);
    }
    if let Some(n) = i.max_size {
        if !(128..=8192).contains(&n) {
            return Err("尺寸无效".into());
        }
        cmd.arg(format!("--max-size={n}"));
    }
    if let Some(b) = i.bit_rate {
        let n = b.strip_suffix(['K', 'M']).unwrap_or(&b);
        if !n.bytes().all(|c| c.is_ascii_digit()) || !n.parse::<u32>().is_ok_and(|n| n > 0) {
            return Err("码率无效".into());
        }
        cmd.arg(format!("--video-bit-rate={b}"));
    }
    if i.turn_screen_off == Some(true) {
        cmd.arg("--turn-screen-off");
    }
    if i.stay_awake == Some(true) {
        cmd.arg("--stay-awake");
    }
    if background() {
        return Err("后台测试模式禁止投屏".into());
    }
    cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

fn allowed(u: &url::Url) -> bool {
    u.scheme() == "https"
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && match u.host_str() {
            Some("api.github.com") => u.as_str() == RELEASE,
            Some("github.com") => u
                .path()
                .starts_with("/Genymobile/scrcpy/releases/download/"),
            Some("objects.githubusercontent.com" | "release-assets.githubusercontent.com") => true,
            _ => false,
        }
}
async fn download(c: &reqwest::Client, s: &str) -> SyncResult<reqwest::Response> {
    let mut u = url::Url::parse(s)?;
    for _ in 0..6 {
        if !allowed(&u) {
            break;
        }
        let r = c.get(u.clone()).send().await?;
        if r.status().is_success() {
            return Ok(r);
        }
        if !r.status().is_redirection() {
            break;
        }
        u = u.join(
            r.headers()
                .get("location")
                .ok_or("缺少跳转地址")?
                .to_str()?,
        )?;
    }
    Err("下载地址未通过验证".into())
}
struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub async fn install(
    root: &Path,
    emit: SyncEventEmitter,
    mut cancel: tokio::sync::oneshot::Receiver<()>,
) -> SyncResult<()> {
    let tools = crate::core::paths::managed(root, Path::new("tools"))?;
    fs::create_dir_all(&tools)?;
    let unique = tools.join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&unique)?;
    let stage = Stage(unique);
    let part = stage.0.join("scrcpy.zip.part");
    let transfer = async {
        let (client, _guard) = build_updater_http_client(10, Some(180))?;
        let raw = super::bounded::http(download(&client, RELEASE).await?, 1024 * 1024).await?;
        let meta: Value = serde_json::from_slice(&raw)?;
        let asset = meta["assets"]
            .as_array()
            .and_then(|a| {
                a.iter().find(|x| {
                    x["name"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("scrcpy-win64-") && s.ends_with(".zip"))
                })
            })
            .ok_or("缺少 Windows 发行包")?;
        let digest = asset["digest"]
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
            .ok_or("缺少 SHA-256")?;
        let total = asset["size"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= 128 * 1024 * 1024)
            .ok_or("包体积异常")?;
        let mut r = download(
            &client,
            asset["browser_download_url"].as_str().ok_or("缺少地址")?,
        )
        .await?;
        let mut f = tokio::fs::File::create(&part).await?;
        let mut received = 0;
        while let Some(bytes) = r.chunk().await? {
            received += bytes.len() as u64;
            if received > total {
                return Err("超出体积上限".into());
            }
            f.write_all(&bytes).await?;
            emit(
                "companion-scrcpy-progress",
                json!({"percent":received*100/total}),
            );
        }
        f.flush().await?;
        drop(f);
        if received != total || sha256_file(&part)? != digest {
            return Err("校验失败".into());
        }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    };
    tokio::select! {biased; _=&mut cancel=>return Err("已取消".into()),r=transfer=>r?}
    let dir = stage.0.join("unpacked");
    extract_update_zip_safe(&part, &dir)?;
    let entries = fs::read_dir(&dir)?.collect::<Result<Vec<_>, _>>()?;
    let src = if entries.len() == 1 {
        entries[0].path()
    } else {
        dir
    };
    if !src.join("scrcpy.exe").is_file() || !src.join("adb.exe").is_file() {
        return Err("工具不完整".into());
    }
    let dst = crate::core::paths::managed(root, Path::new("tools/scrcpy"))?;
    if !matches!(
        cancel.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ) {
        return Err("已取消".into());
    }
    let old = tools.join(format!("previous-{}", uuid::Uuid::new_v4()));
    if dst.exists() {
        fs::rename(&dst, &old)?;
    }
    if let Err(e) = fs::rename(src, &dst) {
        let _ = fs::rename(old, dst);
        return Err(e.into());
    }
    let _ = fs::remove_dir_all(old);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adb_parser_and_validation() {
        let d = devices(
            "List of devices attached\nabc device usb:1 model:Pixel_8\n10.0.0.1:5555 offline\nxyz unauthorized\n",
        );
        assert_eq!(d.len(), 3);
        assert_eq!(d[0]["model"], "Pixel_8");
        assert_eq!(d[1]["transport"], "wireless");
        assert!(wireless("192.168.1.9:5555"));
        for s in ["-s:1", "a:0", "a:65536", "a & echo:1", "a:1;calc", "x y:1"] {
            assert!(!wireless(s));
        }
    }
    #[test]
    fn release_hosts() {
        for s in [
            RELEASE,
            "https://github.com/Genymobile/scrcpy/releases/download/v1/x.zip",
            "https://release-assets.githubusercontent.com/x",
        ] {
            assert!(allowed(&s.parse().unwrap()))
        }
        for s in [
            "https://github.com/evil/repo",
            "https://github.com.evil.org/Genymobile/scrcpy/releases/download/x",
            "http://objects.githubusercontent.com/x",
            "https://evil@objects.githubusercontent.com/x",
        ] {
            assert!(!allowed(&s.parse().unwrap()))
        }
    }
}
