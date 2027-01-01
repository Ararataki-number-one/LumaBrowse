#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
// Linking the real session watcher pulls in comctl32!TaskDialogIndirect via
// Tauri. The GNU lib test executable needs the same v6 manifest as the app.
#[cfg(all(test, windows, target_env = "gnu"))]
// SAFETY: This empty block links only the generated manifest resource. It declares no callable ABI.
#[link(name = "resource", kind = "static", modifiers = "-bundle")]
unsafe extern "C" {}

pub mod accounts;
pub mod automation;
pub mod browser;
pub mod commands;
pub mod core;
pub mod extensions;
#[cfg(test)]
mod ipc_contracts;
mod manager_memory;
pub mod network;
pub mod plugins;
pub mod rollcall;
mod startup;
pub mod sync;
#[cfg(test)]
mod test_cases;
pub mod updater;
use crate::browser::win32_layout;
use crate::core::context::AppState;
pub use startup::StartupError;
use startup::report_startup_error;
use std::sync::Arc;
use tauri::Manager;

pub fn run() {
    if let Err(error) = try_run() {
        report_startup_error(error);
    }
}

pub fn try_run() -> Result<(), StartupError> {
    let Some(builder) = startup::builder()? else {
        return Ok(());
    };
    builder
        .invoke_handler(tauri::generate_handler![
            // System & Window
            commands::system::get_bootstrap_state,
            commands::system::get_prefs,
            commands::system::save_prefs,
            commands::system::window_minimize,
            commands::system::window_suspend_idle,
            commands::system::window_toggle_maximize,
            commands::system::window_close,
            commands::system::window_hide_to_tray,
            commands::system::window_start_dragging,
            commands::system::window_is_maximized,
            commands::system::window_set_theme,
            commands::system::set_window_appearance,
            commands::system::copy_to_clipboard,
            commands::system::list_activities,
            commands::system::clear_activities,
            commands::system::mark_activities_read,
            commands::system::open_data_dir,
            commands::system::export_settings_json,
            commands::system::import_settings_preview,
            commands::system::import_settings_commit,
            commands::system::import_v12_data,
            commands::system::export_profile_backup,
            commands::system::preview_profile_backup,
            commands::system::restore_profile_backup,
            commands::system::clear_profile_data,
            commands::system::analyze_storage_usage,
            commands::system::prune_profile_caches,
            commands::system::compact_database,
            commands::system::run_integrity_health_check,
            commands::system::repair_integrity_issues,
            commands::system::export_activity_logs,
            // Profiles, Projects, Templates, Tags, Live Tabs
            commands::profiles::list_profiles,
            commands::profiles::save_profile,
            commands::profiles::inline_update_profile,
            commands::profiles::clone_profile,
            commands::profiles::batch_clone_profile,
            commands::profiles::list_profile_bookmarks,
            commands::profiles::save_profile_bookmarks,
            commands::profiles::batch_apply_bookmarks,
            commands::profiles::delete_profiles,
            commands::profiles::restore_profiles,
            commands::profiles::purge_trashed_profiles,
            commands::profiles::reorder_profiles,
            commands::profiles::batch_edit_profiles,
            commands::profiles::generate_fingerprint,
            commands::profiles::parse_fingerprint_preset,
            commands::profiles::open_profile,
            commands::profiles::switch_profile_mode,
            commands::profiles::get_memory_telemetry,
            commands::profiles::freeze_profile_background_tabs,
            commands::system::scan_browser_caches,
            commands::system::clean_browser_caches,
            commands::profiles::start_profile_screencast,
            commands::profiles::stop_profile_screencast,
            commands::profiles::send_screencast_input,
            commands::profiles::capture_profile_screenshot,
            commands::profiles::audit_profile_environment,
            commands::profiles::align_profile_to_proxy_geo,
            commands::profiles::fix_profile_environment,
            commands::profiles::update_profile_network_rules,
            commands::profiles::get_profile_network_logs,
            commands::profiles::clear_profile_network_logs,
            commands::profiles::get_ai_activity_overview,
            commands::profiles::get_profile_ai_timeline,
            commands::profiles::set_profile_human_takeover,
            commands::profiles::page_snapshot,
            commands::profiles::page_wait_idle,
            commands::profiles::page_diagnostics,
            commands::profiles::recover_profile_page,
            commands::profiles::page_open_url,
            commands::profiles::page_read_dom,
            commands::profiles::page_click,
            commands::profiles::page_type,
            commands::profiles::page_wait,
            commands::profiles::page_eval_js,
            // v4.0.0 Flagship Suite (Hibernation, Snapshots, Desktop Shortcuts, AI Grid Wall, Synchronizer & RPA Macros)
            commands::flagship::list_hibernated_profiles,
            commands::flagship::hibernate_profile,
            commands::flagship::wake_hibernated_profile,
            commands::flagship::discard_hibernated_profile,
            commands::flagship::list_profile_snapshots,
            commands::flagship::create_profile_snapshot,
            commands::flagship::restore_profile_snapshot,
            commands::flagship::delete_profile_snapshot,
            commands::flagship::create_profile_desktop_shortcut,
            commands::flagship::capture_grid_wall_snapshots,
            commands::flagship::sync_broadcast_action,
            commands::flagship::list_rpa_macros,
            commands::flagship::save_rpa_macro,
            commands::flagship::delete_rpa_macro,
            commands::flagship::run_rpa_macro,
            commands::flagship::audit_all_profiles_summary,
            commands::flagship::fix_all_profiles_environment,
            commands::flagship::hibernate_all_running_profiles,
            commands::flagship::optimize_browser_memory,
            commands::profiles::close_profile,
            commands::profiles::close_all_profiles,
            commands::profiles::focus_profile,
            commands::profiles::list_running_window_rects,
            commands::profiles::arrange_windows,
            commands::profiles::list_all_running_tabs,
            commands::profiles::list_profile_tabs,
            commands::profiles::create_profile_tab,
            commands::profiles::activate_profile_tab,
            commands::profiles::close_profile_tab,
            commands::profiles::save_template,
            commands::profiles::delete_template,
            commands::profiles::save_project,
            commands::profiles::rename_project,
            commands::profiles::delete_project,
            commands::profiles::toggle_favorite_project,
            commands::profiles::set_project_layout,
            commands::profiles::open_project_profiles,
            commands::profiles::close_project_profiles,
            commands::profiles::save_tag,
            commands::profiles::delete_tag,
            commands::profiles::dismiss_recovery,
            commands::profiles::restore_recovery_session,
            // Proxies & Live Bridge
            commands::proxies::list_routes,
            commands::proxies::save_route,
            commands::proxies::delete_routes,
            commands::proxies::deduplicate_routes,
            commands::proxies::batch_update_route_group,
            commands::proxies::smart_parse_proxies,
            commands::proxies::batch_import_routes,
            commands::proxies::assign_proxies_to_profiles,
            commands::proxies::probe_proxies,
            commands::proxies::probe_local_network,
            commands::proxies::probe_proxy_address,
            commands::proxies::sync_route_geo_to_bound_profiles,
            commands::proxies::hot_swap_proxy,
            commands::proxies::sync_profile_geo_from_proxy,
            commands::proxies::get_bridge_snapshot,
            // Kernels
            commands::kernels::list_detected_engines,
            commands::kernels::list_installed_kernels,
            commands::kernels::fetch_kernel_catalog,
            commands::kernels::install_kernel_from_catalog,
            commands::kernels::cancel_kernel_download,
            commands::kernels::install_kernel_from_zip,
            commands::kernels::remove_installed_kernel,
            commands::kernels::set_active_kernel,
            commands::kernels::set_custom_engine_path,
            commands::kernels::inspect_kernels_health,
            commands::kernels::repair_kernel_storage,
            commands::kernels::repair_or_update_kernel,
            commands::kernels::check_kernel_updates_now,
            // Extensions
            commands::extensions::list_extensions,
            commands::extensions::import_extension_folder,
            commands::extensions::import_extension_crx,
            commands::extensions::update_extension_group,
            commands::extensions::attach_extension_to_profiles,
            commands::extensions::remove_extension,
            // Platform Accounts & 2FA
            commands::accounts::list_accounts,
            commands::accounts::save_account,
            commands::accounts::batch_save_accounts,
            commands::accounts::delete_account,
            commands::accounts::copy_account_password,
            commands::accounts::preview_account_totp,
            commands::accounts::batch_preview_totp,
            commands::accounts::copy_account_totp,
            commands::accounts::open_account_in_profile,
            // Cookies
            commands::cookies::list_profile_cookies,
            commands::cookies::preview_import_cookies,
            commands::cookies::import_profile_cookies,
            commands::cookies::export_profile_cookies,
            commands::cookies::clear_profile_cookies,
            commands::cookies::copy_cookies_between_profiles,
            // Local Control API & MCP
            commands::api::get_control_api_status,
            commands::api::set_control_api_enabled,
            commands::api::rotate_control_api_token,
            commands::api::copy_control_api_token,
            commands::api::get_mcp_config_snippet,
            // Personal Workbench Plugin Center, Video Downloader, Cloud Drive Hub & Transfers
            commands::workbench::get_workbench_state,
            commands::workbench::set_workbench_plugin_enabled,
            commands::workbench::set_workbench_plugin_pinned,
            commands::workbench::save_custom_workbench_plugin,
            commands::workbench::import_local_workbench_plugin,
            commands::workbench::remove_workbench_plugin,
            commands::workbench::set_workbench_download_dir,
            commands::workbench::open_workbench_plugin_url,
            commands::workbench::detect_media_engine,
            commands::workbench::install_or_update_yt_dlp,
            commands::workbench::cancel_yt_dlp_install,
            commands::workbench::parse_media_url,
            commands::workbench::start_media_download,
            commands::workbench::parse_cloud_links,
            commands::workbench::probe_cloud_direct_link,
            commands::workbench::save_cloud_bookmark,
            commands::workbench::delete_cloud_bookmark,
            commands::workbench::set_cloud_drive_profile,
            commands::workbench::start_direct_download,
            commands::workbench::list_transfers,
            commands::workbench::cancel_transfer,
            commands::workbench::retry_transfer,
            commands::workbench::remove_transfer,
            commands::workbench::clear_finished_transfers,
            commands::workbench::open_transfer_location,
            commands::workbench::save_workbench_canvas_layout,
            // LumaPocket Sync v2.0 (Iroh P2P, Pairing, Proxy Tunnel, Blob Transfer, Bento Sync & age .lpenv)
            commands::sync::sync_get_companion_status,
            commands::sync::sync_install_scrcpy,
            commands::sync::sync_cancel_scrcpy_install,
            commands::sync::sync_list_adb_devices,
            commands::sync::sync_connect_adb_wireless,
            commands::sync::sync_launch_scrcpy,
            commands::sync::sync_open_external_url,
            commands::sync::sync_run_diagnostics,
            commands::sync::ai_copy_guide,
            commands::sync::ai_quota_command,
            commands::sync::cloud_sync_get_config,
            commands::sync::cloud_sync_save_config,
            commands::sync::cloud_sync_test_connection,
            commands::sync::cloud_sync_push_now,
            commands::sync::cloud_sync_preview_pull,
            commands::sync::cloud_sync_pull_commit,
            commands::sync::sync_get_status,
            commands::sync::sync_start_pairing,
            commands::sync::sync_cancel_pairing,
            commands::sync::sync_respond_pair_request,
            commands::sync::sync_remove_trusted_peer,
            commands::sync::sync_set_profile_enabled,
            commands::sync::sync_dismiss_handoff_notice,
            commands::sync::sync_pull_profile_from_peer,
            commands::sync::sync_push_profile_to_peer,
            commands::sync::sync_export_lpenv,
            commands::sync::sync_preview_lpenv,
            commands::sync::sync_import_lpenv,
            commands::sync::sync_send_file_to_peer,
            commands::sync::sync_workbench_with_peer,
            commands::sync::sync_send_inbox_to_peer,
            commands::sync::sync_list_inbox,
            commands::sync::sync_dismiss_inbox_item,
            commands::sync::sync_fetch_remote_tabs,
            // Portable In-App Auto-Updater
            commands::updater::updater_get_status,
            commands::updater::updater_check_now,
            commands::updater::updater_set_install_on_exit,
            commands::updater::updater_download_update,
            commands::updater::updater_cancel_download,
            commands::updater::updater_skip_version,
            commands::updater::updater_install_and_restart,
            commands::updater::updater_open_staged_dir,
            // Evening Roll-Call Check-in (On-campus & Off-campus)
            commands::rollcall::rollcall_get_status,
            commands::rollcall::rollcall_update_config,
            commands::rollcall::rollcall_sso_start,
            commands::rollcall::rollcall_sms_send,
            commands::rollcall::rollcall_sms_verify,
            commands::rollcall::rollcall_cookie_exchange,
            commands::rollcall::rollcall_probe,
            commands::rollcall::rollcall_run_now,
            commands::rollcall::rollcall_test_notify,
            commands::rollcall::rollcall_import_fzu_dir,
            commands::rollcall::rollcall_normalize_address,
        ])
        .build(tauri::generate_context!())
        .map_err(|_| StartupError::Tauri)?
        .run(move |app, event| {
            if let tauri::RunEvent::Exit = event
                && let Some(exit_update) = app.try_state::<Arc<AppState>>()
            {
                win32_layout::clear_sensitive_clipboard();
                exit_update.stop_and_flush();
                let _ = exit_update.updater.install_pending(
                    &exit_update.data_dir,
                    &exit_update.exe_dir,
                    false,
                );
            }
        });
    Ok(())
}
