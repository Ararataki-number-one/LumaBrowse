//! Pure-Rust loopback W3C WebDriver HTTP/1.1 client for Servo (`servoshell.exe --webdriver=<port>`).
//!
//! Enables Servo Rust profiles to enjoy feature parity with Chromium CDP:
//! live tab listing/switching/creation, PNG screenshots, live polling observer,
//! interactive mouse/wheel/keyboard/text takeover, and MCP direct webpage control.
use crate::browser::cdp::CdpTarget;
use crate::core::vault::Result;
use crate::network::address::valid;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

const MAX_BODY: usize = 16 * 1024 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(6);

fn connect(port: u16, timeout: Duration) -> Result<BufReader<TcpStream>> {
    if port == 0 {
        return Err("WebDriver 端口无效".into());
    }
    let s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), timeout)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    s.set_nodelay(true)?;
    Ok(BufReader::new(s))
}

fn read_chunked(reader: &mut impl BufRead) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let hex = line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex, 16).map_err(|_| "WebDriver 分块编码无效")?;
        if chunk_len == 0 {
            // Drain trailing CRLF
            line.clear();
            let _ = reader.read_line(&mut line);
            break;
        }
        if out.len().saturating_add(chunk_len) > MAX_BODY {
            return Err("WebDriver 响应体过大".into());
        }
        let start = out.len();
        out.resize(start + chunk_len, 0);
        reader.read_exact(&mut out[start..])?;
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf)?;
    }
    Ok(out)
}

fn request_with_timeout(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, Value)> {
    let mut reader = connect(port, timeout)?;
    let payload = match body {
        Some(v) => serde_json::to_vec(v)?,
        None => Vec::new(),
    };
    let req_head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    reader.get_mut().write_all(req_head.as_bytes())?;
    if !payload.is_empty() {
        reader.get_mut().write_all(&payload)?;
    }
    reader.get_mut().flush()?;

    let mut status_line = String::new();
    reader.read_line(&mut status_line)?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("WebDriver HTTP 响应状态行无效")?;

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, val)) = line.trim_end_matches(['\r', '\n']).split_once(':') {
            let lower = name.trim().to_ascii_lowercase();
            let v = val.trim();
            if lower == "content-length" {
                content_length = v.parse::<usize>().ok();
            } else if lower == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }

    let raw = if chunked {
        read_chunked(&mut reader)?
    } else if let Some(len) = content_length {
        if len > MAX_BODY {
            return Err("WebDriver 响应体过大".into());
        }
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        buf
    } else {
        let mut buf = Vec::new();
        reader.take(MAX_BODY as u64 + 1).read_to_end(&mut buf)?;
        if buf.len() > MAX_BODY {
            return Err("WebDriver 响应体过大".into());
        }
        buf
    };

    let json_val = if raw.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&raw).unwrap_or_else(|_| json!({}))
    };
    Ok((status, json_val))
}

fn check_wd_reply(status: u16, body: Value, op: &str) -> Result<Value> {
    if (200..300).contains(&status) {
        return Ok(body.get("value").cloned().unwrap_or(body));
    }
    let msg = body
        .pointer("/value/message")
        .and_then(Value::as_str)
        .or_else(|| body.pointer("/value/error").and_then(Value::as_str))
        .unwrap_or("WebDriver 调用失败");
    Err(format!("Servo WebDriver {op} 失败 ({status}): {msg}").into())
}

pub fn create_session(port: u16, timeout: Duration) -> Result<String> {
    let (status, body) = request_with_timeout(
        port,
        "POST",
        "/session",
        Some(&json!({ "capabilities": { "alwaysMatch": {} } })),
        timeout,
    )?;
    let val = check_wd_reply(status, body, "create_session")?;
    val.get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "Servo WebDriver 未返回有效 sessionId".into())
}

pub fn delete_session(port: u16, session_id: &str) -> Result<()> {
    let _ = request_with_timeout(
        port,
        "DELETE",
        &format!("/session/{session_id}"),
        None,
        Duration::from_secs(2),
    );
    Ok(())
}

pub fn get_url(port: u16, session_id: &str, timeout: Duration) -> Result<String> {
    let (st, body) = request_with_timeout(
        port,
        "GET",
        &format!("/session/{session_id}/url"),
        None,
        timeout,
    )?;
    let val = check_wd_reply(st, body, "get_url")?;
    Ok(val.as_str().unwrap_or_default().to_owned())
}

pub fn get_title(port: u16, session_id: &str, timeout: Duration) -> Result<String> {
    let (st, body) = request_with_timeout(
        port,
        "GET",
        &format!("/session/{session_id}/title"),
        None,
        timeout,
    )?;
    let val = check_wd_reply(st, body, "get_title")?;
    Ok(val.as_str().unwrap_or_default().to_owned())
}

pub fn navigate(port: u16, session_id: &str, url: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed != "about:blank" && !valid(trimmed) {
        return Err("导航网址必须以 http:// 或 https:// 开头".into());
    }
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/url"),
        Some(&json!({ "url": trimmed })),
        Duration::from_secs(12),
    )?;
    let _ = check_wd_reply(st, body, "navigate")?;
    Ok(())
}

pub fn refresh(port: u16, session_id: &str) -> Result<()> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/refresh"),
        Some(&json!({})),
        DEFAULT_TIMEOUT,
    )?;
    let _ = check_wd_reply(st, body, "refresh")?;
    Ok(())
}

pub fn go_back(port: u16, session_id: &str) -> Result<()> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/back"),
        Some(&json!({})),
        DEFAULT_TIMEOUT,
    )?;
    let _ = check_wd_reply(st, body, "back")?;
    Ok(())
}

pub fn go_forward(port: u16, session_id: &str) -> Result<()> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/forward"),
        Some(&json!({})),
        DEFAULT_TIMEOUT,
    )?;
    let _ = check_wd_reply(st, body, "forward")?;
    Ok(())
}

pub fn window_handles(port: u16, session_id: &str, timeout: Duration) -> Result<Vec<String>> {
    let (st, body) = request_with_timeout(
        port,
        "GET",
        &format!("/session/{session_id}/window/handles"),
        None,
        timeout,
    )?;
    let val = check_wd_reply(st, body, "window_handles")?;
    Ok(val
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default())
}

pub fn current_handle(port: u16, session_id: &str, timeout: Duration) -> Result<String> {
    let (st, body) = request_with_timeout(
        port,
        "GET",
        &format!("/session/{session_id}/window"),
        None,
        timeout,
    )?;
    let val = check_wd_reply(st, body, "current_handle")?;
    Ok(val.as_str().unwrap_or_default().to_owned())
}

pub fn switch_window(port: u16, session_id: &str, handle: &str) -> Result<()> {
    switch_with_timeout(port, session_id, handle, DEFAULT_TIMEOUT)
}

pub(crate) fn switch_with_timeout(
    port: u16,
    session_id: &str,
    handle: &str,
    timeout: Duration,
) -> Result<()> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/window"),
        Some(&json!({ "handle": handle })),
        timeout.min(DEFAULT_TIMEOUT),
    )?;
    let _ = check_wd_reply(st, body, "switch_window")?;
    Ok(())
}

pub fn new_tab(port: u16, session_id: &str, url: &str) -> Result<CdpTarget> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/window/new"),
        Some(&json!({ "type": "tab" })),
        DEFAULT_TIMEOUT,
    )?;
    let val = check_wd_reply(st, body, "new_tab")?;
    let handle = val
        .get("handle")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !handle.is_empty() {
        switch_window(port, session_id, &handle)?;
    }
    if !url.trim().is_empty() && url.trim() != "about:blank" {
        navigate(port, session_id, url)?;
    }
    let title = get_title(port, session_id, Duration::from_secs(2)).unwrap_or_default();
    let cur_url = get_url(port, session_id, Duration::from_secs(2)).unwrap_or_else(|_| url.into());
    Ok(CdpTarget {
        id: if handle.is_empty() {
            "servo-main".into()
        } else {
            handle
        },
        title,
        url: cur_url,
        ws_url: format!("http://127.0.0.1:{port}/session/{session_id}"),
    })
}

pub fn close_tab(port: u16, session_id: &str, handle: &str) -> Result<()> {
    if !handle.is_empty() {
        let _ = switch_window(port, session_id, handle);
    }
    let (st, body) = request_with_timeout(
        port,
        "DELETE",
        &format!("/session/{session_id}/window"),
        None,
        DEFAULT_TIMEOUT,
    )?;
    let _ = check_wd_reply(st, body, "close_tab")?;
    Ok(())
}

pub fn list_tabs(port: u16, session_id: &str, timeout: Duration) -> Result<Vec<CdpTarget>> {
    let handles = window_handles(port, session_id, timeout)?;
    let cur = current_handle(port, session_id, timeout).unwrap_or_default();
    let cur_url = get_url(port, session_id, timeout).unwrap_or_default();
    let cur_title = get_title(port, session_id, timeout).unwrap_or_default();
    let base_url = format!("http://127.0.0.1:{port}/session/{session_id}");

    if handles.is_empty() {
        if cur_url.is_empty() && cur_title.is_empty() {
            return Ok(Vec::new());
        }
        return Ok(vec![CdpTarget {
            id: if cur.is_empty() {
                "servo-main".into()
            } else {
                cur
            },
            title: cur_title,
            url: cur_url,
            ws_url: base_url,
        }]);
    }

    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        let is_cur = h == cur || (cur.is_empty() && out.is_empty());
        out.push(CdpTarget {
            id: h,
            title: if is_cur {
                cur_title.clone()
            } else {
                "Servo 标签页".into()
            },
            url: if is_cur {
                cur_url.clone()
            } else {
                String::new()
            },
            ws_url: base_url.clone(),
        });
    }
    Ok(out)
}

pub fn screenshot_png_base64(port: u16, session_id: &str, timeout: Duration) -> Result<String> {
    let (st, body) = request_with_timeout(
        port,
        "GET",
        &format!("/session/{session_id}/screenshot"),
        None,
        timeout,
    )?;
    let val = check_wd_reply(st, body, "screenshot")?;
    val.as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "Servo WebDriver 截图返回为空".into())
}

pub fn execute_sync(port: u16, session_id: &str, script: &str, args: Vec<Value>) -> Result<Value> {
    execute_with_timeout(port, session_id, script, args, Duration::from_secs(10))
}

pub(crate) fn execute_with_timeout(
    port: u16,
    session_id: &str,
    script: &str,
    args: Vec<Value>,
    timeout: Duration,
) -> Result<Value> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/execute/sync"),
        Some(&json!({ "script": script, "args": args })),
        timeout,
    )?;
    check_wd_reply(st, body, "execute_sync")
}

pub fn perform_actions(port: u16, session_id: &str, actions: Value) -> Result<()> {
    let (st, body) = request_with_timeout(
        port,
        "POST",
        &format!("/session/{session_id}/actions"),
        Some(&json!({ "actions": actions })),
        Duration::from_secs(4),
    )?;
    let _ = check_wd_reply(st, body, "perform_actions")?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn dispatch_mouse(
    port: u16,
    session_id: &str,
    event_type: &str,
    x: f64,
    y: f64,
    button: &str,
    delta_x: f64,
    delta_y: f64,
) -> Result<()> {
    let xi = x.clamp(0.0, 16384.0).round() as i64;
    let yi = y.clamp(0.0, 16384.0).round() as i64;
    let btn = match button {
        "middle" => 1,
        "right" => 2,
        _ => 0,
    };
    let actions = match event_type {
        "mousePressed" => json!([{
            "type": "pointer",
            "id": "luma-mouse",
            "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "duration": 0, "x": xi, "y": yi, "origin": "viewport" },
                { "type": "pointerDown", "button": btn }
            ]
        }]),
        "mouseReleased" => json!([{
            "type": "pointer",
            "id": "luma-mouse",
            "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "duration": 0, "x": xi, "y": yi, "origin": "viewport" },
                { "type": "pointerUp", "button": btn }
            ]
        }]),
        "mouseMoved" => json!([{
            "type": "pointer",
            "id": "luma-mouse",
            "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "duration": 0, "x": xi, "y": yi, "origin": "viewport" }
            ]
        }]),
        "mouseWheel" => json!([{
            "type": "wheel",
            "id": "luma-wheel",
            "actions": [
                {
                    "type": "scroll",
                    "duration": 0,
                    "x": xi,
                    "y": yi,
                    "deltaX": delta_x.clamp(-4000.0, 4000.0).round() as i64,
                    "deltaY": delta_y.clamp(-4000.0, 4000.0).round() as i64,
                    "origin": "viewport"
                }
            ]
        }]),
        _ => return Ok(()),
    };
    // Try W3C Actions first; fall back to JS scroll/click if Servo build omits wheel action
    if perform_actions(port, session_id, actions).is_err() && event_type == "mouseWheel" {
        let _ = execute_sync(
            port,
            session_id,
            "window.scrollBy(arguments[0], arguments[1]); return true;",
            vec![json!(delta_x), json!(delta_y)],
        );
    }
    Ok(())
}

fn w3c_key_value(key: &str) -> Option<String> {
    let mapped = match key {
        "Enter" => "\u{E007}",
        "Backspace" => "\u{E003}",
        "Tab" => "\u{E004}",
        "Escape" => "\u{E00C}",
        "ArrowLeft" => "\u{E012}",
        "ArrowUp" => "\u{E013}",
        "ArrowRight" => "\u{E014}",
        "ArrowDown" => "\u{E015}",
        "Delete" => "\u{E017}",
        "Home" => "\u{E011}",
        "End" => "\u{E010}",
        "PageUp" => "\u{E00E}",
        "PageDown" => "\u{E00F}",
        other if other.chars().count() == 1 => other,
        _ => return None,
    };
    Some(mapped.to_owned())
}

pub fn dispatch_key(port: u16, session_id: &str, event_type: &str, key: &str) -> Result<()> {
    let Some(val) = w3c_key_value(key) else {
        return Ok(());
    };
    let act_type = match event_type {
        "keyDown" | "rawKeyDown" => "keyDown",
        "keyUp" => "keyUp",
        _ => return Ok(()),
    };
    let _ = perform_actions(
        port,
        session_id,
        json!([{
            "type": "key",
            "id": "luma-kb",
            "actions": [{ "type": act_type, "value": val }]
        }]),
    );
    Ok(())
}

pub fn insert_text(port: u16, session_id: &str, text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let script = r#"
      const txt = String(arguments[0] || '');
      const el = document.activeElement;
      if (el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA')) {
        const start = typeof el.selectionStart === 'number' ? el.selectionStart : el.value.length;
        const end = typeof el.selectionEnd === 'number' ? el.selectionEnd : el.value.length;
        const next = el.value.slice(0, start) + txt + el.value.slice(end);
        const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        const desc = Object.getOwnPropertyDescriptor(proto, 'value');
        if (desc && desc.set) desc.set.call(el, next); else el.value = next;
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        return true;
      }
      if (el && el.isContentEditable) {
        document.execCommand('insertText', false, txt);
        return true;
      }
      return false;
    "#;
    let _ = execute_sync(port, session_id, script, vec![json!(text)])?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::thread;

    pub(crate) fn spawn_mock_webdriver() -> (u16, Arc<AtomicBool>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let handle = thread::spawn(move || {
            let mut cur_url = "https://servo.test/home".to_owned();
            let mut cur_title = "Servo Rust Home".to_owned();
            while !stop_flag.load(Ordering::Acquire) {
                let Ok((mut sock, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let _ = sock.set_nonblocking(false);
                let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
                let mut r = BufReader::new(sock.try_clone().unwrap());
                let mut req_line = String::new();
                if r.read_line(&mut req_line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':')
                        && k.eq_ignore_ascii_case("content-length")
                    {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                if len > 0 {
                    let _ = r.read_exact(&mut body);
                }
                let req_json: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
                let resp = match (method, path) {
                    ("POST", "/session") => json!({ "value": { "sessionId": "wd-sess-1" } }),
                    ("GET", "/session/wd-sess-1/window/handles") => {
                        json!({ "value": ["win-1"] })
                    }
                    ("GET", "/session/wd-sess-1/window") => json!({ "value": "win-1" }),
                    ("GET", "/session/wd-sess-1/url") => json!({ "value": cur_url }),
                    ("GET", "/session/wd-sess-1/title") => json!({ "value": cur_title }),
                    ("POST", "/session/wd-sess-1/url") => {
                        if let Some(u) = req_json["url"].as_str() {
                            cur_url = u.to_owned();
                            cur_title = format!("Loaded {u}");
                        }
                        json!({ "value": null })
                    }
                    ("GET", "/session/wd-sess-1/screenshot") => {
                        json!({ "value": "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" })
                    }
                    ("POST", "/session/wd-sess-1/execute/sync") => {
                        let s = req_json["script"].as_str().unwrap_or("");
                        if s.contains("totalTextLength") {
                            json!({
                                "value": {
                                    "url": cur_url,
                                    "title": cur_title,
                                    "text": "Hello Servo Rust",
                                    "elements": [{"index": 0, "tag": "button", "text": "Submit", "selector": "#go"}]
                                }
                            })
                        } else if s.contains("compactTree") {
                            json!({"value":{"url":cur_url,"elements":[{"ref":"e1","tag":"button"}]}})
                        } else if s.contains("interactiveCount") || s.contains("signature:") {
                            json!({"value":{"url":cur_url,"title":cur_title,"interactiveCount":1,"readyState":"complete","signature":[1,2,3]}})
                        } else if s.contains("clicked") {
                            json!({ "value": { "matched": true, "tag": "button", "text": "Submit", "url": cur_url } })
                        } else {
                            json!({ "value": { "ok": true, "typed": true } })
                        }
                    }
                    ("POST", "/session/wd-sess-1/actions") => json!({ "value": null }),
                    ("DELETE", "/session/wd-sess-1") => json!({ "value": null }),
                    _ => json!({ "value": null }),
                };
                let bytes = resp.to_string();
                let _ = write!(
                    sock,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    bytes.len(),
                    bytes
                );
            }
        });
        (port, stop, handle)
    }

    #[test]
    fn webdriver_session_tabs_navigate_screenshot_and_script_roundtrip() -> Result<()> {
        let (port, stop, handle) = spawn_mock_webdriver();
        let sid = create_session(port, Duration::from_secs(2))?;
        assert_eq!(sid, "wd-sess-1");
        let tabs = list_tabs(port, &sid, Duration::from_secs(2))?;
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].url, "https://servo.test/home");

        navigate(port, &sid, "https://example.org/dashboard")?;
        assert_eq!(
            get_url(port, &sid, Duration::from_secs(2))?,
            "https://example.org/dashboard"
        );
        let png = screenshot_png_base64(port, &sid, Duration::from_secs(2))?;
        assert!(png.starts_with("iVBOR"));
        dispatch_mouse(port, &sid, "mousePressed", 10.0, 20.0, "left", 0.0, 0.0)?;
        delete_session(port, &sid)?;
        stop.store(true, Ordering::Release);
        let _ = handle.join();
        Ok(())
    }
}
