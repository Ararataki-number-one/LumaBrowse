//! Runtime manager, single-flight execution, interactive SMS 2FA session store,
//! P2P sync payload helpers, and CST (UTC+8) automatic daily scheduler.

use super::auth::{AuthOutcome, PendingSecondAuth, cookie_login, start_sso_login};
use super::crypto::{random_f64, random_hex};
use super::model::{
    ActionResult, DayPlanCache, PendingSmsView, RollCallConfig, RollCallConfigPatch,
    RollCallRuntimeState, RollCallStatusSnapshot, RunLocation, RunRecord, SmsSendResponse,
    SsoStartResponse, mask_secret, normalize_actual_location, scrub_secrets,
};
use super::notify::send_notification;
use super::protocol::{
    ProtocolError, RollCallHttpClient, cst_now, do_checkin, jitter_location, jitter_radius_m,
    matched_vacation, parse_clock_hm, parse_init, resolve_location,
};
use super::store::RollCallStore;
use chrono::Timelike;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SMS_SESSION_TTL_SECS: u64 = 600;

pub struct RollCallManager {
    store: RollCallStore,
    config: Mutex<RollCallConfig>,
    state: Mutex<RollCallRuntimeState>,
    runs: Mutex<Vec<RunRecord>>,
    running: AtomicBool,
    scheduler_started: AtomicBool,
    sms_sessions: Mutex<HashMap<String, PendingSecondAuth>>,
    base_url_override: Option<String>,
}

impl RollCallManager {
    pub fn new(data_dir: &Path) -> Self {
        let store = RollCallStore::new(data_dir);
        let config = store.load_config();
        let state = store.load_state();
        let runs = store.load_runs();
        Self {
            store,
            config: Mutex::new(config),
            state: Mutex::new(state),
            runs: Mutex::new(runs),
            running: AtomicBool::new(false),
            scheduler_started: AtomicBool::new(false),
            sms_sessions: Mutex::new(HashMap::new()),
            base_url_override: None,
        }
    }

    #[cfg(test)]
    pub fn new_with_base_url(data_dir: &Path, base_url: String) -> Self {
        let mut mgr = Self::new(data_dir);
        mgr.base_url_override = Some(base_url);
        mgr
    }

    pub fn start_scheduler(self: &Arc<Self>) {
        if self.scheduler_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(30));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                let Some(mgr) = weak.upgrade() else {
                    break;
                };
                mgr.scheduler_tick().await;
            }
        });
    }

    pub fn status_snapshot(&self) -> RollCallStatusSnapshot {
        let cfg = self.current_config();
        let st = self.current_state();
        let runs = self.runs.lock().map(|g| g.clone()).unwrap_or_default();
        let now_cst = cst_now();
        let today = now_cst.format("%Y-%m-%d").to_string();
        let today_done = st.last_success_date == today
            || st
                .day_cache
                .as_ref()
                .is_some_and(|c| c.date == today && c.checked);
        let active_vacation = matched_vacation(&cfg, now_cst.date_naive());
        let pending_sms = self.latest_pending_sms();

        RollCallStatusSnapshot {
            has_credential: cfg.has_any_credential(),
            has_location: cfg.has_location(),
            config: cfg.masked_view(),
            state: st,
            running: self.running.load(Ordering::SeqCst),
            today_date: today,
            today_done,
            active_vacation,
            pending_sms,
            recent_runs: runs.into_iter().take(25).collect(),
        }
    }

    pub fn update_config(
        &self,
        patch: RollCallConfigPatch,
    ) -> Result<RollCallStatusSnapshot, String> {
        let mut cfg = self.current_config();
        if let Some(v) = patch.auto_enabled {
            cfg.auto_enabled = v;
        }
        if let Some(v) = patch.username {
            cfg.username = v.trim().to_owned();
        }
        if let Some(v) = patch.password {
            cfg.password = v;
        }
        if let Some(v) = patch.token {
            cfg.token = v.trim().to_owned();
        }
        if let Some(v) = patch.cookie {
            cfg.cookie = v.trim().to_owned();
        }
        if let Some(v) = patch.longitude {
            cfg.longitude = v.trim().to_owned();
        }
        if let Some(v) = patch.latitude {
            cfg.latitude = v.trim().to_owned();
        }
        if let Some(v) = patch.actual_location {
            cfg.actual_location = normalize_actual_location(&v);
        }
        if let Some(mut locs) = patch.locations {
            for item in &mut locs {
                item.longitude = item.longitude.trim().to_owned();
                item.latitude = item.latitude.trim().to_owned();
                item.actual_location = normalize_actual_location(&item.actual_location);
                if !item.weight.is_finite() || item.weight <= 0.0 {
                    item.weight = 1.0;
                }
            }
            cfg.locations = locs;
        }
        if let Some(v) = patch.location_jitter_m
            && v.is_finite()
            && v >= 0.0
        {
            cfg.location_jitter_m = v;
        }
        if let Some(sched) = patch.schedule {
            cfg.schedule = sched;
        }
        if let Some(ranges) = patch.skip_ranges {
            cfg.skip_ranges = ranges;
        }
        if let Some(v) = patch.notify_type {
            cfg.notify.notify_type = v.trim().to_ascii_lowercase();
        }
        if let Some(v) = patch.serverchan_key {
            cfg.notify.serverchan_key = v.trim().to_owned();
        }
        if let Some(v) = patch.pushplus_token {
            cfg.notify.pushplus_token = v.trim().to_owned();
        }
        if let Some(v) = patch.bark_url {
            cfg.notify.bark_url = v.trim().to_owned();
        }
        if let Some(v) = patch.wecom_webhook {
            cfg.notify.wecom_webhook = v.trim().to_owned();
        }
        cfg.updated_at_ms = now_ms();
        self.save_and_set_config(cfg)?;
        Ok(self.status_snapshot())
    }

    pub fn import_fzu_dir(&self, source_dir: &Path) -> Result<RollCallStatusSnapshot, String> {
        let mut cfg = self.store.import_fzu_data_dir(source_dir)?;
        cfg.updated_at_ms = now_ms();
        self.save_and_set_config(cfg)?;
        Ok(self.status_snapshot())
    }

    /// Export full decrypted config for encrypted Iroh P2P sync to a trusted paired phone.
    pub fn export_for_sync(&self) -> RollCallConfig {
        self.current_config()
    }

    /// Merge incoming full config received from a trusted paired phone over Iroh P2P.
    pub fn import_from_sync(
        &self,
        mut incoming: RollCallConfig,
    ) -> Result<RollCallStatusSnapshot, String> {
        let existing = self.current_config();
        if incoming.password.is_empty()
            && !existing.password.is_empty()
            && incoming.username == existing.username
        {
            incoming.password = existing.password;
        }
        if incoming.token.is_empty() && !existing.token.is_empty() {
            incoming.token = existing.token;
        }
        if incoming.cookie.is_empty() && !existing.cookie.is_empty() {
            incoming.cookie = existing.cookie;
        }
        incoming.actual_location = normalize_actual_location(&incoming.actual_location);
        for loc in &mut incoming.locations {
            loc.actual_location = normalize_actual_location(&loc.actual_location);
        }
        incoming.updated_at_ms = now_ms();
        self.save_and_set_config(incoming)?;
        Ok(self.status_snapshot())
    }

    pub async fn start_sso(
        &self,
        username_opt: Option<String>,
        password_opt: Option<String>,
        save_credentials: bool,
    ) -> Result<SsoStartResponse, String> {
        let mut cfg = self.current_config();
        let username = username_opt
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| cfg.username.clone());
        let password = password_opt
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| cfg.password.clone());
        if username.is_empty() || password.is_empty() {
            return Err("请先输入福州大学统一身份认证学号和密码".into());
        }
        if save_credentials {
            cfg.username = username.clone();
            cfg.password = password.clone();
            cfg.updated_at_ms = now_ms();
            self.save_and_set_config(cfg.clone())?;
        }
        match start_sso_login(&username, &password).await? {
            AuthOutcome::Token(tok) => {
                let mut latest = self.current_config();
                latest.token = tok.clone();
                if save_credentials {
                    latest.username = username;
                    latest.password = password;
                }
                latest.updated_at_ms = now_ms();
                self.save_and_set_config(latest)?;
                Ok(SsoStartResponse {
                    status: "token_ready".into(),
                    message: "登录成功，已自动保存晚点名凭证 Token".into(),
                    token_preview: mask_secret(&tok),
                    pending_sms: None,
                })
            }
            AuthOutcome::SecondAuthRequired(pending) => {
                let sid = format!("sms-{}", random_hex(6));
                let view = PendingSmsView {
                    session_id: sid.clone(),
                    phone_masked: pending.phone_masked(),
                    tip: pending.tip.clone(),
                    resend_after_secs: pending.resend_after_secs(),
                    expire_secs: pending.expire_secs,
                };
                if let Ok(mut map) = self.sms_sessions.lock() {
                    map.retain(|_, v| v.created_at.elapsed().as_secs() < SMS_SESSION_TTL_SECS);
                    map.insert(sid, pending);
                }
                Ok(SsoStartResponse {
                    status: "sms_required".into(),
                    message: format!(
                        "校外网络触发短信二次验证（{}），请点击发送验证码",
                        view.phone_masked
                    ),
                    token_preview: String::new(),
                    pending_sms: Some(view),
                })
            }
        }
    }

    pub async fn send_sms_code(&self, session_id: &str) -> Result<SmsSendResponse, String> {
        let mut pending = self.take_sms_session(session_id)?;
        let res = pending.send_code().await;
        self.put_sms_session(session_id.to_owned(), pending);
        let info = res?;
        Ok(SmsSendResponse {
            ok: true,
            message: format!("验证码已发送，{} 秒内有效", info.expire_secs),
            resend_after_secs: info.interval_secs,
            expire_secs: info.expire_secs,
        })
    }

    pub async fn verify_sms_code(
        &self,
        session_id: &str,
        code: &str,
    ) -> Result<SsoStartResponse, String> {
        let mut pending = self.take_sms_session(session_id)?;
        match pending.verify_code(code).await {
            Ok(tok) => {
                let mut cfg = self.current_config();
                cfg.token = tok.clone();
                cfg.updated_at_ms = now_ms();
                self.save_and_set_config(cfg)?;
                Ok(SsoStartResponse {
                    status: "token_ready".into(),
                    message: "短信验证成功！已换取并加密保存晚点名凭证 Token".into(),
                    token_preview: mask_secret(&tok),
                    pending_sms: None,
                })
            }
            Err(e) => {
                self.put_sms_session(session_id.to_owned(), pending);
                Err(e)
            }
        }
    }

    pub async fn exchange_cookie(
        &self,
        raw_cookie: Option<String>,
        save_cookie: bool,
    ) -> Result<SsoStartResponse, String> {
        let mut cfg = self.current_config();
        let raw = raw_cookie
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| cfg.cookie.clone());
        let tok = cookie_login(&raw).await?;
        cfg.token = tok.clone();
        if save_cookie {
            cfg.cookie = raw;
        }
        cfg.updated_at_ms = now_ms();
        self.save_and_set_config(cfg)?;
        Ok(SsoStartResponse {
            status: "token_ready".into(),
            message: "Cookie 换票成功，已自动更新晚点名 Token".into(),
            token_preview: mask_secret(&tok),
            pending_sms: None,
        })
    }

    pub async fn test_notify(&self) -> Result<ActionResult, String> {
        let cfg = self.current_config();
        if cfg.notify.notify_type.is_empty() || cfg.notify.notify_type == "none" {
            return Err(
                "当前未选择推送渠道（请在推送设置中选择 Server酱 / PushPlus / Bark / 企业微信）"
                    .into(),
            );
        }
        send_notification(
            &cfg.notify,
            "lulu浏览器 · 晚点名签到推送测试",
            "如果你收到这条消息，说明晚点名签到结果推送通道已正常工作。",
        )
        .await?;
        Ok(ActionResult {
            ok: true,
            message: "测试推送发送成功".into(),
            run: None,
        })
    }

    /// Execute a probe (dry_run = true) or real check-in (dry_run = false).
    pub async fn run_now(
        &self,
        mode: &str,
        dry_run: bool,
        force: bool,
    ) -> Result<ActionResult, String> {
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("当前已有一轮晚点名任务正在执行，请稍候".into());
        }
        let guard = RunningGuard(&self.running);
        let rec = self.execute_flow(mode, dry_run, force).await;
        drop(guard);
        let ok = matches!(
            rec.status.as_str(),
            "success" | "already_checked" | "probe_ok" | "vacation" | "no_plan"
        );
        let msg = if !rec.error.is_empty() {
            rec.error.clone()
        } else {
            rec.logs
                .last()
                .cloned()
                .unwrap_or_else(|| rec.status.clone())
        };
        Ok(ActionResult {
            ok,
            message: msg,
            run: Some(rec),
        })
    }

    async fn execute_flow(&self, mode_in: &str, dry_run: bool, force: bool) -> RunRecord {
        let started_ms = now_ms();
        let now_cst = cst_now();
        let today = now_cst.format("%Y-%m-%d").to_string();
        let id = format!("{}-{}", now_cst.format("%Y%m%dT%H%M%S"), random_hex(2));
        let mode = if dry_run { "probe" } else { mode_in }.to_owned();
        let mut logs: Vec<String> = Vec::new();
        let mut cfg = self.current_config();

        let mut rec = RunRecord {
            id: id.clone(),
            mode: mode.clone(),
            status: "error".into(),
            started_at_ms: started_ms,
            finished_at_ms: started_ms,
            campus: String::new(),
            is_late: false,
            location: None,
            error: String::new(),
            logs: Vec::new(),
        };

        if !force
            && !dry_run
            && let Some(vac) = matched_vacation(&cfg, now_cst.date_naive())
        {
            rec.status = "vacation".into();
            logs.push(format!("今日处于假期区间「{vac}」内，自动跳过"));
            return self.finalize_run(rec, logs, &cfg, &today).await;
        }

        if !cfg.has_any_credential() {
            rec.status = "skipped".into();
            logs.push("未配置账号凭据（Token / Cookie / 学号密码），跳过执行".into());
            return self.finalize_run(rec, logs, &cfg, &today).await;
        }

        let mut token = cfg.token.trim().to_owned();
        let mut minted_now = false;
        if token.is_empty() {
            match self.mint_token_silent(&cfg).await {
                Ok((fresh, src)) => {
                    token = fresh.clone();
                    minted_now = true;
                    cfg.token = fresh.clone();
                    let _ = self.persist_refreshed_token(&fresh);
                    logs.push(format!(
                        "已通过 {src} 自动换取 Token（{}）",
                        mask_secret(&fresh)
                    ));
                }
                Err(e) => {
                    rec.status = "error".into();
                    rec.error = scrub_secrets(&e, &cfg);
                    logs.push(format!("自动换取 Token 失败：{}", rec.error));
                    return self.finalize_run(rec, logs, &cfg, &today).await;
                }
            }
        }

        let mut client =
            match RollCallHttpClient::new(self.base_url_override.as_deref(), token.clone()) {
                Ok(c) => c,
                Err(e) => {
                    rec.error = scrub_secrets(&e.to_string(), &cfg);
                    return self.finalize_run(rec, logs, &cfg, &today).await;
                }
            };

        let mut init_res = client.init().await;
        let mut mint_fail: Option<String> = None;
        if init_res.is_err() && !minted_now && cfg.has_login_credential() {
            logs.push("init 失败，尝试自动刷新 Token 后重试…".into());
            match self.mint_token_silent(&cfg).await {
                Ok((fresh, src)) if !fresh.is_empty() && fresh != token => {
                    cfg.token = fresh.clone();
                    let _ = self.persist_refreshed_token(&fresh);
                    if let Ok(next_client) =
                        RollCallHttpClient::new(self.base_url_override.as_deref(), fresh)
                    {
                        client = next_client;
                        init_res = client.init().await;
                        if init_res.is_ok() {
                            logs.push(format!("通过 {src} 刷新 Token 后 init 成功"));
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    mint_fail = Some(e);
                }
            }
        }

        let init_data = match init_res {
            Ok(d) => d,
            Err(err) => {
                let mut detail = err.to_string();
                if let Some(mf) = mint_fail {
                    detail.push_str("；自动刷新 Token 失败：");
                    detail.push_str(&mf);
                }
                rec.status = match err {
                    ProtocolError::TokenRejected(_) => "error".into(),
                    _ => "no_plan".into(),
                };
                rec.error = scrub_secrets(&detail, &cfg);
                logs.push(format!("获取今日计划失败：{}", rec.error));
                return self.finalize_run(rec, logs, &cfg, &today).await;
            }
        };

        let plan = match parse_init(&init_data) {
            Ok(p) => p,
            Err(e) => {
                rec.error = scrub_secrets(&e.to_string(), &cfg);
                logs.push(format!("解析 init 失败：{}", rec.error));
                return self.finalize_run(rec, logs, &cfg, &today).await;
            }
        };

        self.update_state(|st| {
            st.day_cache = Some(DayPlanCache {
                date: today.clone(),
                start: plan.start.clone(),
                end: plan.end.clone(),
                late_line: plan.late_line.clone(),
                has_plan: plan.has_plan,
                checked: plan.checked,
                fstate: plan.fstate.clone(),
                polygon_count: plan.polygon_count,
                fetched_at_ms: now_ms(),
            });
            if plan.checked {
                st.last_success_date = today.clone();
            }
        });

        logs.push(format!(
            "今日计划：状态={}，时段 {}-{}，围栏 {} 个",
            if plan.fstate.is_empty() {
                "-"
            } else {
                &plan.fstate
            },
            plan.start,
            plan.end,
            plan.polygon_count
        ));

        if !dry_run && plan.checked {
            rec.status = "already_checked".into();
            logs.push("学校端显示今日已完成晚点名签到，无需重复提交".into());
            return self.finalize_run(rec, logs, &cfg, &today).await;
        }
        if !plan.has_plan || plan.polygon_count == 0 {
            rec.status = "no_plan".into();
            logs.push("今日暂无晚点名计划（schoolData 为空）".into());
            return self.finalize_run(rec, logs, &cfg, &today).await;
        }

        let mut draw = random_f64;
        if dry_run {
            match resolve_location(&cfg, &mut draw) {
                Ok(place) => {
                    let radius = jitter_radius_m(&cfg);
                    let (lon, lat, jittered) = if radius > 0.0 {
                        let (jl, ja) = jitter_location(place.lon, place.lat, radius, &mut draw);
                        (jl, ja, true)
                    } else {
                        (place.lon, place.lat, false)
                    };
                    match client.check(lon, lat, &plan.range_json).await {
                        Ok(hits) if !hits.is_empty() => {
                            let campus = hits[0].name.clone();
                            rec.status = "probe_ok".into();
                            rec.campus = if campus.is_empty() {
                                hits[0].id.clone()
                            } else {
                                campus
                            };
                            rec.location = Some(RunLocation {
                                lon,
                                lat,
                                label: place.label,
                                jittered,
                                actual_location: place.actual_location,
                            });
                            logs.push(format!(
                                "定位预检通过（未真实打卡）：命中「{}」({:.5}, {:.5})",
                                rec.campus, lon, lat
                            ));
                        }
                        Ok(_) => {
                            rec.status = "out_of_range".into();
                            rec.error = format!(
                                "定位预检未命中学校围栏（{:.5}, {:.5}），请重新在地图上选点",
                                lon, lat
                            );
                            logs.push(rec.error.clone());
                        }
                        Err(e) => {
                            rec.error = scrub_secrets(&e.to_string(), &cfg);
                            logs.push(format!("预检请求失败：{}", rec.error));
                        }
                    }
                }
                Err(e) => {
                    rec.error = scrub_secrets(&e.to_string(), &cfg);
                    logs.push(rec.error.clone());
                }
            }
            return self.finalize_run(rec, logs, &cfg, &today).await;
        }

        match do_checkin(&client, &cfg, &plan, &mut draw, |m| logs.push(m)).await {
            Ok(outcome) => {
                rec.status = "success".into();
                rec.campus = outcome.campus.clone();
                rec.is_late = outcome.is_late;
                rec.location = Some(RunLocation {
                    lon: outcome.place.lon,
                    lat: outcome.place.lat,
                    label: outcome.place.label.clone(),
                    jittered: outcome.jittered,
                    actual_location: outcome.place.actual_location.clone(),
                });
                logs.push(format!(
                    "晚点名签到成功！校区={} 坐标={:.5},{:.5} 迟到={}",
                    outcome.campus, outcome.place.lon, outcome.place.lat, outcome.is_late
                ));
                self.update_state(|st| {
                    st.last_success_date = today.clone();
                    if let Some(cache) = st.day_cache.as_mut() {
                        cache.checked = true;
                        cache.fstate = "SUCCESS".into();
                    }
                });
            }
            Err(ProtocolError::OutOfRange(m)) => {
                rec.status = "out_of_range".into();
                rec.error = scrub_secrets(&m, &cfg);
                logs.push(rec.error.clone());
            }
            Err(ProtocolError::NoPlan(m)) => {
                rec.status = "no_plan".into();
                rec.error = scrub_secrets(&m, &cfg);
                logs.push(rec.error.clone());
            }
            Err(e) => {
                rec.status = "error".into();
                rec.error = scrub_secrets(&e.to_string(), &cfg);
                logs.push(format!("签到失败：{}", rec.error));
            }
        }
        self.finalize_run(rec, logs, &cfg, &today).await
    }

    async fn finalize_run(
        &self,
        mut rec: RunRecord,
        logs: Vec<String>,
        cfg: &RollCallConfig,
        today: &str,
    ) -> RunRecord {
        rec.finished_at_ms = now_ms();
        rec.logs = logs.into_iter().take(20).collect();
        self.update_state(|st| {
            st.last_attempt_ms = rec.finished_at_ms;
            st.last_run_id = rec.id.clone();
        });
        if let Ok(updated) = self.store.append_run(rec.clone())
            && let Ok(mut guard) = self.runs.lock()
        {
            *guard = updated;
        }
        // Send external push notification on success / error / out_of_range (deduplicated per day+status)
        if rec.mode != "probe"
            && matches!(rec.status.as_str(), "success" | "error" | "out_of_range")
        {
            let should_push = self.mark_notified_if_new(today, &rec.status);
            if should_push && !cfg.notify.notify_type.is_empty() && cfg.notify.notify_type != "none"
            {
                let title = match rec.status.as_str() {
                    "success" => "晚点名签到成功",
                    "out_of_range" => "晚点名定位不在学校围栏内",
                    _ => "晚点名签到失败，请处理",
                };
                let detail = if rec.error.is_empty() {
                    rec.logs.join("\n")
                } else {
                    rec.error.clone()
                };
                let _ = send_notification(&cfg.notify, title, &detail).await;
            }
        }
        rec
    }

    async fn mint_token_silent(
        &self,
        cfg: &RollCallConfig,
    ) -> Result<(String, &'static str), String> {
        if !cfg.cookie.trim().is_empty() {
            match cookie_login(&cfg.cookie).await {
                Ok(tok) => return Ok((tok, "浏览器 Cookie")),
                Err(e) if cfg.username.trim().is_empty() || cfg.password.is_empty() => {
                    return Err(e);
                }
                Err(_) => {}
            }
        }
        if !cfg.username.trim().is_empty() && !cfg.password.is_empty() {
            match start_sso_login(&cfg.username, &cfg.password).await? {
                AuthOutcome::Token(tok) => return Ok((tok, "账号密码 SSO")),
                AuthOutcome::SecondAuthRequired(p) => {
                    return Err(format!(
                        "校外 IP 触发短信二次验证（{}），请打开晚点名页面的「登录弹窗」输入 6 位短信验证码完成授权",
                        p.phone_masked()
                    ));
                }
            }
        }
        Err("未配置可用的 Cookie 或学号密码".into())
    }

    async fn scheduler_tick(&self) {
        let cfg = self.current_config();
        if !cfg.auto_enabled || !cfg.has_any_credential() || !cfg.has_location() {
            return;
        }
        let now_cst = cst_now();
        let today = now_cst.format("%Y-%m-%d").to_string();
        if matched_vacation(&cfg, now_cst.date_naive()).is_some() {
            return;
        }
        let st = self.current_state();
        if st.last_success_date == today {
            return;
        }
        let now_min = now_cst.hour() * 60 + now_cst.minute();
        let win_start = parse_clock_hm(&cfg.schedule.window_start)
            .map(|(h, m)| h * 60 + m)
            .unwrap_or(21 * 60 + 30);
        let win_end = parse_clock_hm(&cfg.schedule.window_end)
            .map(|(h, m)| h * 60 + m)
            .unwrap_or(23 * 60 + 59);
        if now_min < win_start || now_min > win_end {
            return;
        }
        let jitter = cfg.schedule.time_jitter_minutes.clamp(0.0, 20.0) as u32;
        for slot in &cfg.schedule.times {
            let Some((sh, sm)) = parse_clock_hm(slot) else {
                continue;
            };
            let base_min = sh * 60 + sm;
            let offset = deterministic_jitter(&today, slot, jitter);
            let target_min = (base_min + offset).min(win_end);
            if now_min >= target_min && now_min <= target_min + 10 {
                let slot_key = format!("{today}|{slot}");
                if st.last_slot_key == slot_key {
                    return;
                }
                self.update_state(|s| s.last_slot_key = slot_key.clone());
                let _ = self.run_now("scheduled", false, false).await;
                return;
            }
        }
    }

    fn persist_refreshed_token(&self, token: &str) -> Result<(), String> {
        let mut cfg = self.current_config();
        cfg.token = token.to_owned();
        cfg.updated_at_ms = now_ms();
        self.save_and_set_config(cfg)
    }

    fn save_and_set_config(&self, cfg: RollCallConfig) -> Result<(), String> {
        self.store.save_config(&cfg)?;
        if let Ok(mut guard) = self.config.lock() {
            *guard = cfg;
        }
        Ok(())
    }

    fn current_config(&self) -> RollCallConfig {
        self.config.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn current_state(&self) -> RollCallRuntimeState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn update_state(&self, f: impl FnOnce(&mut RollCallRuntimeState)) {
        if let Ok(mut guard) = self.state.lock() {
            f(&mut guard);
            let _ = self.store.save_state(&guard);
        }
    }

    fn mark_notified_if_new(&self, today: &str, status: &str) -> bool {
        let mut is_new = false;
        self.update_state(|st| {
            st.notified.retain(|k, _| k == today);
            let list = st.notified.entry(today.to_owned()).or_default();
            if !list.iter().any(|s| s == status) {
                list.push(status.to_owned());
                is_new = true;
            }
        });
        is_new
    }

    fn latest_pending_sms(&self) -> Option<PendingSmsView> {
        let mut map = self.sms_sessions.lock().ok()?;
        map.retain(|_, v| v.created_at.elapsed().as_secs() < SMS_SESSION_TTL_SECS);
        map.iter().next().map(|(sid, p)| PendingSmsView {
            session_id: sid.clone(),
            phone_masked: p.phone_masked(),
            tip: p.tip.clone(),
            resend_after_secs: p.resend_after_secs(),
            expire_secs: p.expire_secs,
        })
    }

    fn take_sms_session(&self, sid: &str) -> Result<PendingSecondAuth, String> {
        let mut map = self
            .sms_sessions
            .lock()
            .map_err(|_| "短信会话锁不可用".to_owned())?;
        map.retain(|_, v| v.created_at.elapsed().as_secs() < SMS_SESSION_TTL_SECS);
        map.remove(sid)
            .ok_or_else(|| "二次认证会话已过期或不存在，请重新点击「登录并获取凭证」".to_owned())
    }

    fn put_sms_session(&self, sid: String, pending: PendingSecondAuth) {
        if let Ok(mut map) = self.sms_sessions.lock() {
            map.insert(sid, pending);
        }
    }
}

struct RunningGuard<'a>(&'a AtomicBool);
impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn deterministic_jitter(date: &str, slot: &str, max_min: u32) -> u32 {
    if max_min == 0 {
        return 0;
    }
    let mut hash = 2166136261u32;
    for b in date
        .bytes()
        .chain(std::iter::once(b'|'))
        .chain(slot.bytes())
    {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash % (max_min + 1)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
