use super::system_proxy::is_loopback_host;

pub(super) fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) fn build_friendly_http_502(host: &str, reason: &str, is_direct: bool) -> Vec<u8> {
    let safe_host = html_escape(host);
    let safe_reason = html_escape(reason);
    let single_word_hint = !host.is_empty() && !host.contains('.') && !is_loopback_host(host);
    let (title, body_html) = if single_word_hint {
        (
            format!("「{safe_host}」不是完整网址"),
            format!(
                "<p>当前内核（Ungoogled-Chromium）默认关闭地址栏搜索引擎，直接输入关键词 <code>{safe_host}</code> 会被当作无后缀域名 <code>http://{safe_host}/</code> 访问，因此无法解析。</p>\
                 <ul>\
                   <li>请直接输入完整网址访问，例如 <code>https://{safe_host}.com</code></li>\
                   <li>如需在地址栏直接搜索关键词，可在地址栏打开 <code>chrome://settings/search</code>，将默认搜索引擎设为 <b>Google</b> 或 <b>Bing</b></li>\
                 </ul>"
            ),
        )
    } else if is_direct {
        (
            format!("无法连接到 {safe_host}"),
            format!(
                "<p>当前窗口处于「本机网络（自动跟随 Windows 系统代理）」模式，但连接目标站点失败（{safe_reason}）。</p>\
                 <ul>\
                   <li>如访问海外站点，请确认本机代理软件（如 Clash / v2rayN）已开启系统代理且正常运行</li>\
                   <li>也可在 LumaBrowse 窗口列表点击 <b>+</b> 按钮为本窗口绑定一条独立代理线路</li>\
                 </ul>"
            ),
        )
    } else {
        (
            format!("独立代理连接失败：{safe_host}"),
            format!(
                "<p>当前窗口绑定的独立代理无法完成连接（{safe_reason}）。为防止多号防关联 IP 泄漏，系统已严格拦截，不会回退至本机网络。</p>\
                 <ul>\
                   <li>请在 LumaBrowse「代理 IP」页面测速检查该线路是否可用</li>\
                   <li>或点击窗口列表的 <b>+</b> 按钮零重启热切至其他健康线路</li>\
                 </ul>"
            ),
        )
    };
    let html = format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>{title} - LumaBrowse</title>\
         <style>body{{font-family:'Segoe UI','Microsoft YaHei UI',sans-serif;background:#f5f7fa;color:#1e293b;margin:0;padding:48px 20px;}}\
         .card{{max-width:580px;margin:0 auto;background:#fff;border:1px solid #e2e8f0;border-radius:14px;padding:28px 30px;box-shadow:0 8px 28px rgba(15,23,42,.06);}}\
         h1{{margin:0 0 12px;font-size:19px;color:#0f172a;}}p,li{{font-size:13.5px;line-height:1.7;color:#475569;}}\
         ul{{padding-left:20px;margin:12px 0 0;}}code{{background:#f1f5f9;border:1px solid #e2e8f0;border-radius:5px;padding:1px 6px;font-size:12.5px;color:#1d4ed8;}}\
         .foot{{margin-top:18px;padding-top:12px;border-top:1px solid #f1f5f9;font-size:12px;color:#94a3b8;}}</style></head>\
         <body><div class=\"card\"><h1>{title}</h1>{body_html}<div class=\"foot\">LumaBrowse Local Proxy Bridge · HTTP 502</div></div></body></html>"
    );
    format!(
        "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    )
    .into_bytes()
}
