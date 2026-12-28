//! Unified dual-engine direct webpage automation (zero Playwright required):
//! Operates identically over Chromium loopback CDP and Servo loopback W3C WebDriver,
//! powering Control API `/api/v1/profiles/:id/page/*`, `lumactl`, and stdio MCP tools.
pub use crate::browser::page_types::{
    ClickArgs, EvalArgs, OpenUrlArgs, ReadDomArgs, TypeArgs, WaitArgs,
};
use crate::browser::{
    cdp::{self, CdpTarget, Client},
    webdriver,
};
use crate::core::vault::Result;
use crate::network::address::valid;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub enum PageBackend {
    Cdp(u16),
    WebDriver { port: u16, session_id: String },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveFingerprintProbe {
    pub webdriver: bool,
    pub user_agent: String,
    pub platform: String,
    pub timezone: String,
    pub languages: Vec<String>,
    pub hardware_concurrency: u64,
    pub device_pixel_ratio: f64,
}

fn select_cdp_target(port: u16, target_id: Option<&str>) -> Result<CdpTarget> {
    let targets = cdp::list_page_targets(port)?;
    if let Some(wanted) = target_id.filter(|s| !s.trim().is_empty())
        && let Some(found) = targets.iter().find(|t| t.id == wanted)
    {
        return Ok(found.clone());
    }
    if let Some(visible) = targets
        .iter()
        .find(|t| cdp::is_user_visible_tab_url(&t.url))
    {
        return Ok(visible.clone());
    }
    targets
        .into_iter()
        .next()
        .ok_or_else(|| "当前窗口没有可操作的网页标签".into())
}

fn eval_on_backend(backend: &PageBackend, target_id: Option<&str>, js_body: &str) -> Result<Value> {
    match backend {
        PageBackend::Cdp(port) => {
            let target = select_cdp_target(*port, target_id)?;
            let mut client = Client::open(&target.ws_url)?;
            let wrapped = format!("(() => {{ {js_body} }})()");
            let reply = client.call(
                "Runtime.evaluate",
                json!({
                    "expression": wrapped,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
            )?;
            if let Some(exc) = reply.get("exceptionDetails") {
                let msg = exc
                    .pointer("/exception/description")
                    .and_then(Value::as_str)
                    .or_else(|| exc.get("text").and_then(Value::as_str))
                    .unwrap_or("页面脚本执行异常");
                return Err(msg.into());
            }
            Ok(reply
                .pointer("/result/value")
                .cloned()
                .unwrap_or(Value::Null))
        }
        PageBackend::WebDriver { port, session_id } => {
            if let Some(tid) = target_id.filter(|s| !s.trim().is_empty()) {
                let _ = webdriver::switch_window(*port, session_id, tid);
            }
            webdriver::execute_sync(*port, session_id, js_body, Vec::new())
        }
    }
}

pub fn open_url(backend: &PageBackend, args: &OpenUrlArgs) -> Result<Value> {
    let trimmed = args.url.trim();
    if trimmed != "about:blank" && !valid(trimmed) {
        return Err("网址必须以 http:// 或 https:// 开头".into());
    }
    match backend {
        PageBackend::Cdp(port) => {
            let target = select_cdp_target(*port, args.target_id.as_deref())?;
            let mut client = Client::open(&target.ws_url)?;
            let _ = client.call("Page.enable", json!({}));
            client.call("Page.navigate", json!({ "url": trimmed }))?;
            if let Some(ms) = args.wait_ms.filter(|&v| v > 0) {
                thread::sleep(Duration::from_millis(ms.min(8000)));
            }
            let info = eval_on_backend(
                backend,
                Some(&target.id),
                "return { url: location.href, title: document.title, readyState: document.readyState };",
            )
            .unwrap_or_else(|_| json!({ "url": trimmed, "title": "", "readyState": "loading" }));
            Ok(info)
        }
        PageBackend::WebDriver { port, session_id } => {
            if let Some(tid) = args.target_id.as_deref().filter(|s| !s.trim().is_empty()) {
                let _ = webdriver::switch_window(*port, session_id, tid);
            }
            webdriver::navigate(*port, session_id, trimmed)?;
            if let Some(ms) = args.wait_ms.filter(|&v| v > 0) {
                thread::sleep(Duration::from_millis(ms.min(8000)));
            }
            let url = webdriver::get_url(*port, session_id, Duration::from_secs(3))
                .unwrap_or_else(|_| trimmed.into());
            let title =
                webdriver::get_title(*port, session_id, Duration::from_secs(3)).unwrap_or_default();
            Ok(json!({ "url": url, "title": title, "readyState": "complete" }))
        }
    }
}

pub fn read_dom(backend: &PageBackend, args: &ReadDomArgs) -> Result<Value> {
    let selector = serde_json::to_string(args.selector.as_deref().unwrap_or(""))?;
    let max_chars = args.max_chars.unwrap_or(8000).clamp(500, 64_000);
    let max_elements = args.max_elements.unwrap_or(60).clamp(5, 200);
    let script = format!(
        r#"
        const rootSel = {selector};
        const maxChars = {max_chars};
        const maxEls = {max_elements};
        const root = rootSel ? document.querySelector(rootSel) : (document.body || document.documentElement);
        if (!root) return {{ found: false, url: location.href, title: document.title, text: '', elements: [] }};
        const rawText = (root.innerText || root.textContent || '').replace(/\s+/g, ' ').trim();
        const text = rawText.length > maxChars ? rawText.slice(0, maxChars) + '…' : rawText;
        const nodes = root.querySelectorAll('a,button,input,textarea,select,[role="button"],[role="link"],[role="textbox"]');
        const elements = [];
        const cssEscape = (s) => String(s || '').replace(/([ #;?%&,.+*~':"!^$[\]()=>|/@])/g, '\\$1');
        for (let i = 0; i < nodes.length && elements.length < maxEls; i++) {{
          const el = nodes[i];
          const rect = el.getBoundingClientRect ? el.getBoundingClientRect() : {{ width: 0, height: 0 }};
          const visible = rect.width > 0 && rect.height > 0;
          const tag = (el.tagName || '').toLowerCase();
          let sel = tag;
          if (el.id) sel = '#' + cssEscape(el.id);
          else if (el.getAttribute && el.getAttribute('data-testid')) sel = '[data-testid="' + el.getAttribute('data-testid') + '"]';
          else if (el.name) sel = tag + '[name="' + el.name + '"]';
          const label = (el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('placeholder') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
          elements.push({{
            index: elements.length,
            tag,
            id: el.id || '',
            type: el.type || '',
            role: el.getAttribute ? (el.getAttribute('role') || '') : '',
            text: label,
            href: tag === 'a' ? (el.href || '').slice(0, 200) : '',
            placeholder: el.getAttribute ? (el.getAttribute('placeholder') || '').slice(0, 80) : '',
            selector: sel,
            visible
          }});
        }}
        return {{
          found: true,
          url: location.href,
          title: document.title,
          text,
          totalTextLength: rawText.length,
          elements
        }};
        "#
    );
    eval_on_backend(backend, args.target_id.as_deref(), &script)
}

pub fn click(backend: &PageBackend, args: &ClickArgs) -> Result<Value> {
    if let (Some(x), Some(y)) = (args.x, args.y)
        && args.selector.as_deref().unwrap_or("").is_empty()
        && args.text.as_deref().unwrap_or("").is_empty()
    {
        if !x.is_finite() || !y.is_finite() {
            return Err("点击坐标无效".into());
        }
        match backend {
            PageBackend::Cdp(port) => {
                let target = select_cdp_target(*port, args.target_id.as_deref())?;
                let mut client = Client::open(&target.ws_url)?;
                for ev in ["mousePressed", "mouseReleased"] {
                    client.call(
                        "Input.dispatchMouseEvent",
                        json!({
                            "type": ev,
                            "x": x.clamp(0.0, 16384.0),
                            "y": y.clamp(0.0, 16384.0),
                            "button": "left",
                            "clickCount": 1
                        }),
                    )?;
                }
                return Ok(json!({ "matched": true, "clicked": true, "x": x, "y": y }));
            }
            PageBackend::WebDriver { port, session_id } => {
                webdriver::dispatch_mouse(
                    *port,
                    session_id,
                    "mousePressed",
                    x,
                    y,
                    "left",
                    0.0,
                    0.0,
                )?;
                webdriver::dispatch_mouse(
                    *port,
                    session_id,
                    "mouseReleased",
                    x,
                    y,
                    "left",
                    0.0,
                    0.0,
                )?;
                return Ok(json!({ "matched": true, "clicked": true, "x": x, "y": y }));
            }
        }
    }

    let sel = serde_json::to_string(args.selector.as_deref().unwrap_or(""))?;
    let txt = serde_json::to_string(args.text.as_deref().unwrap_or(""))?;
    let script = format!(
        r#"
        const sel = {sel};
        const txt = {txt}.trim().toLowerCase();
        let el = sel ? document.querySelector(sel) : null;
        if (!el && txt) {{
          const all = document.querySelectorAll('a,button,input[type="submit"],input[type="button"],[role="button"],[role="link"],span,div,label');
          for (const node of all) {{
            const t = (node.innerText || node.value || node.getAttribute('aria-label') || '').trim().toLowerCase();
            if (t && (t === txt || t.includes(txt))) {{ el = node; break; }}
          }}
        }}
        if (!el) return {{ matched: false, clicked: false, error: '未找到匹配元素' }};
        if (el.scrollIntoView) el.scrollIntoView({{ block: 'center', inline: 'center' }});
        if (el.focus) el.focus();
        el.click();
        return {{
          matched: true,
          clicked: true,
          tag: (el.tagName || '').toLowerCase(),
          text: (el.innerText || el.value || '').trim().slice(0, 80),
          url: location.href
        }};
        "#
    );
    eval_on_backend(backend, args.target_id.as_deref(), &script)
}

pub fn type_text(backend: &PageBackend, args: &TypeArgs) -> Result<Value> {
    if args.selector.trim().is_empty() {
        return Err("请提供目标输入框的 CSS selector".into());
    }
    let sel = serde_json::to_string(args.selector.trim())?;
    let txt = serde_json::to_string(&args.text)?;
    let clear = args.clear.unwrap_or(true);
    let press_enter = args.press_enter.unwrap_or(false);
    let script = format!(
        r#"
        const el = document.querySelector({sel});
        if (!el) return {{ matched: false, typed: false, error: '未找到输入元素' }};
        if (el.scrollIntoView) el.scrollIntoView({{ block: 'center' }});
        if (el.focus) el.focus();
        const incoming = {txt};
        if (el.isContentEditable) {{
          el.textContent = {clear} ? incoming : (el.textContent || '') + incoming;
          el.dispatchEvent(new Event('input', {{ bubbles: true }}));
        }} else {{
          const nextVal = {clear} ? incoming : (String(el.value || '') + incoming);
          const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
          const desc = Object.getOwnPropertyDescriptor(proto, 'value');
          if (desc && desc.set) desc.set.call(el, nextVal); else el.value = nextVal;
          el.dispatchEvent(new Event('input', {{ bubbles: true }}));
          el.dispatchEvent(new Event('change', {{ bubbles: true }}));
        }}
        if ({press_enter}) {{
          el.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true }}));
          el.dispatchEvent(new KeyboardEvent('keyup', {{ key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true }}));
          if (el.form && typeof el.form.requestSubmit === 'function') el.form.requestSubmit();
        }}
        return {{ matched: true, typed: true, tag: (el.tagName || '').toLowerCase(), length: incoming.length }};
        "#
    );
    eval_on_backend(backend, args.target_id.as_deref(), &script)
}

pub fn wait_for(backend: &PageBackend, args: &WaitArgs) -> Result<Value> {
    let sel = args.selector.as_deref().unwrap_or("").trim();
    let txt = args.text.as_deref().unwrap_or("").trim();
    if sel.is_empty() && txt.is_empty() {
        return Err("请至少指定 selector 或 text".into());
    }
    let timeout = Duration::from_millis(args.timeout_ms.unwrap_or(5000).clamp(100, 15_000));
    let started = Instant::now();
    let sel_js = serde_json::to_string(sel)?;
    let txt_js = serde_json::to_string(txt)?;
    let check_script = format!(
        r#"
        const sel = {sel_js};
        const txt = {txt_js};
        let ok = false;
        if (sel) ok = Boolean(document.querySelector(sel));
        if (!ok && txt) ok = (document.body ? (document.body.innerText || '') : '').includes(txt);
        return {{ matched: ok, url: location.href, title: document.title }};
        "#
    );
    loop {
        if let Ok(val) = eval_on_backend(backend, args.target_id.as_deref(), &check_script)
            && val["matched"].as_bool() == Some(true)
        {
            return Ok(json!({
                "matched": true,
                "elapsedMs": started.elapsed().as_millis() as u64,
                "url": val["url"],
                "title": val["title"],
            }));
        }
        if started.elapsed() >= timeout {
            return Ok(json!({
                "matched": false,
                "timedOut": true,
                "elapsedMs": started.elapsed().as_millis() as u64,
            }));
        }
        thread::sleep(Duration::from_millis(120));
    }
}

pub fn eval_js(backend: &PageBackend, args: &EvalArgs) -> Result<Value> {
    let expr = args.expression.trim();
    if expr.is_empty() || expr.len() > 32_768 {
        return Err("JS 表达式为空或超出长度限制 (32 KiB)".into());
    }
    let body = if expr.contains("return ") {
        expr.to_owned()
    } else {
        format!("return ({expr});")
    };
    let val = eval_on_backend(backend, args.target_id.as_deref(), &body)?;
    let serialized = serde_json::to_string(&val).unwrap_or_default();
    if serialized.len() > 131_072 {
        return Err("JS 执行返回值超过 128 KiB 安全上限".into());
    }
    Ok(json!({ "result": val }))
}

/// Evaluates live fingerprint signals inside a running Chromium/Servo window for audit verification.
pub fn probe_live_fingerprint(backend: &PageBackend) -> Result<LiveFingerprintProbe> {
    let val = eval_on_backend(
        backend,
        None,
        r#"
        return {
          webdriver: Boolean(navigator.webdriver),
          userAgent: String(navigator.userAgent || ''),
          platform: String(navigator.platform || ''),
          timezone: String((Intl.DateTimeFormat().resolvedOptions() || {}).timeZone || ''),
          languages: Array.isArray(navigator.languages) ? navigator.languages.map(String) : [],
          hardwareConcurrency: Number(navigator.hardwareConcurrency || 0),
          devicePixelRatio: Number(window.devicePixelRatio || 1)
        };
        "#,
    )?;
    Ok(LiveFingerprintProbe {
        webdriver: val["webdriver"].as_bool().unwrap_or(false),
        user_agent: val["userAgent"].as_str().unwrap_or_default().to_owned(),
        platform: val["platform"].as_str().unwrap_or_default().to_owned(),
        timezone: val["timezone"].as_str().unwrap_or_default().to_owned(),
        languages: val["languages"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        hardware_concurrency: val["hardwareConcurrency"].as_u64().unwrap_or(0),
        device_pixel_ratio: val["devicePixelRatio"].as_f64().unwrap_or(1.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::webdriver::tests::spawn_mock_webdriver;
    use std::sync::atomic::Ordering;

    #[test]
    fn page_automation_works_over_servo_webdriver() -> Result<()> {
        let (port, stop, handle) = spawn_mock_webdriver();
        let sid = webdriver::create_session(port, Duration::from_secs(2))?;
        let backend = PageBackend::WebDriver {
            port,
            session_id: sid,
        };

        let nav = open_url(
            &backend,
            &OpenUrlArgs {
                url: "https://example.org/app".into(),
                target_id: None,
                wait_ms: None,
            },
        )?;
        assert_eq!(nav["url"], "https://example.org/app");

        let dom = read_dom(&backend, &ReadDomArgs::default())?;
        assert_eq!(dom["text"], "Hello Servo Rust");
        assert_eq!(dom["elements"][0]["selector"], "#go");

        let clicked = click(
            &backend,
            &ClickArgs {
                selector: Some("#go".into()),
                ..Default::default()
            },
        )?;
        assert_eq!(clicked["matched"], true);

        let typed = type_text(
            &backend,
            &TypeArgs {
                selector: "input[name=q]".into(),
                text: "rust servo".into(),
                clear: Some(true),
                press_enter: Some(true),
                target_id: None,
            },
        )?;
        assert_eq!(typed["typed"], true);

        stop.store(true, Ordering::Release);
        let _ = handle.join();
        Ok(())
    }
}
