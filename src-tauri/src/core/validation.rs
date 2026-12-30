use crate::core::Result;

/// Decode the exact byte count returned by RegGetValueW, including the NUL.
/// Reject malformed data instead of silently truncating an endpoint.
pub(crate) fn registry_text(buf: &[u16], bytes: u32) -> Option<String> {
    if !bytes.is_multiple_of(2) {
        return None;
    }
    let (nul, text) = buf.get(..bytes as usize / 2)?.split_last()?;
    if *nul != 0 || text.contains(&0) {
        return None;
    }
    String::from_utf16(text).ok()
}

pub fn label(raw: &str, max: usize, required: bool) -> Result<String> {
    let s = raw.trim();
    if (required && s.is_empty())
        || s.chars().count() > max
        || s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(format!("名称或文本无效，最多 {max} 个字符，请勿使用控制字符").into());
    }
    Ok(s.to_owned())
}

pub fn multiline_note(raw: &str, max: usize) -> Result<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let s = normalized.trim();
    if s.chars().count() > max
        || s.chars().any(|c| {
            (c.is_control() && c != '\n' && c != '\t')
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(format!("备注无效，最多 {max} 个字符，请勿使用非法控制字符").into());
    }
    Ok(s.to_owned())
}

pub fn local_path(raw: &str) -> Result<String> {
    if raw.chars().any(char::is_control) {
        return Err("路径不能包含控制字符".into());
    }
    label(raw, 260, false)
}

pub fn clean_title(raw: &str, limit: usize) -> String {
    raw.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .skip_while(|c| c.is_whitespace())
        .take(limit)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

pub fn normalize_runtime(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "camoucat" | "camoufox" => "camoucat".into(),
        "servo" | "servoshell" => "servo".into(),
        _ => "chromium".into(),
    }
}

pub(crate) fn public_label(s: &str) -> &str {
    if s.contains(['\\', '/', '@', '?', '=']) || s.chars().any(char::is_control) {
        "•••"
    } else {
        s
    }
}

/// Drop the whole free-text field when its format suggests a credential.
/// Structured account and proxy fields are masked separately at their source.
pub(crate) fn activity_text(s: &str) -> &str {
    let lower = zeroize::Zeroizing::new(s.to_ascii_lowercase());
    if [
        "sk-",
        "bearer ",
        "authorization:",
        "api_key",
        "api-key",
        "apikey",
        "password=",
        "password:",
        "otpauth:",
        "totp_secret",
        "totpsecret",
        "token=",
        "token:",
        "access_token",
        "dpapi:v1:",
        "aiza",
    ]
    .iter()
    .any(|x| lower.contains(x))
        || (s.contains('@') && s.contains(':'))
    {
        "•••"
    } else {
        s
    }
}
