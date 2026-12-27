/// Returns true if `url` points to a local per-launch startup dashboard page
/// (e.g. `http://127.0.0.1:<port>/dashboard.html?...` or `http://localhost:<port>/dashboard.html`).
pub fn is_dashboard_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let is_local = host == "127.0.0.1"
        || host.eq_ignore_ascii_case("localhost")
        || host == "[::1]"
        || host == "::1";
    if !is_local {
        return false;
    }
    let path = parsed.path().to_ascii_lowercase();
    path == "/dashboard.html" || path.starts_with("/dashboard/")
}

/// Strips stale per-launch `http://127.0.0.1:<old_port>/dashboard.html*` URLs while preserving
/// every normal user tab untouched.
pub fn filter_dashboard_urls(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    urls.into_iter().filter(|u| !is_dashboard_url(u)).collect()
}
