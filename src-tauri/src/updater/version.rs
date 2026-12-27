use crate::browser::win32_layout;
use std::cmp::Ordering as CmpOrdering;

/// Returns the optional loopback test manifest URL ONLY when running under `#[cfg(test)]`
/// or `LUMA_TEST_BACKGROUND=1`, AND the URL strictly starts with `http://127.0.0.1:`.
pub fn test_manifest_url_override() -> Option<String> {
    if !(cfg!(test) || win32_layout::background_test_mode()) {
        return None;
    }
    let raw = std::env::var("LUMA_TEST_UPDATE_MANIFEST_URL").ok()?;
    let trimmed = raw.trim().to_owned();
    if trimmed.starts_with("http://127.0.0.1:") {
        Some(trimmed)
    } else {
        None
    }
}

/// Parses `--updated-from <version>` from process CLI arguments on startup.
pub fn parse_updated_from_arg<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let s = arg.as_ref();
        if let Some(rest) = s.strip_prefix("--updated-from=") {
            let clean = rest.trim();
            if !clean.is_empty() && clean.len() <= 64 {
                return Some(clean.to_owned());
            }
        } else if s == "--updated-from"
            && let Some(next) = iter.next()
        {
            let clean = next.as_ref().trim();
            if !clean.is_empty() && clean.len() <= 64 {
                return Some(clean.to_owned());
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedSemver {
    pub(super) major: u64,
    pub(super) minor: u64,
    pub(super) patch: u64,
    pub(super) prerelease: Vec<String>,
}

pub(super) fn parse_semver(raw: &str) -> ParsedSemver {
    let trimmed = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('+')
        .next()
        .unwrap_or_default();
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (trimmed, None),
    };
    let mut nums = core.split('.').map(|part| {
        part.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);
    let prerelease = pre
        .map(|p| {
            p.split('.')
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    ParsedSemver {
        major,
        minor,
        patch,
        prerelease,
    }
}

/// Strict SemVer 2.0 comparison supporting leading `v` and pre-release tags.
pub fn compare_semver(a: &str, b: &str) -> CmpOrdering {
    let va = parse_semver(a);
    let vb = parse_semver(b);
    match (va.major, va.minor, va.patch).cmp(&(vb.major, vb.minor, vb.patch)) {
        CmpOrdering::Equal => {}
        ord => return ord,
    }
    match (va.prerelease.is_empty(), vb.prerelease.is_empty()) {
        (true, true) => CmpOrdering::Equal,
        (true, false) => CmpOrdering::Greater, // release > prerelease
        (false, true) => CmpOrdering::Less,
        (false, false) => {
            for (ia, ib) in va.prerelease.iter().zip(vb.prerelease.iter()) {
                let ord = match (ia.parse::<u64>(), ib.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => CmpOrdering::Less,
                    (Err(_), Ok(_)) => CmpOrdering::Greater,
                    (Err(_), Err(_)) => ia.cmp(ib),
                };
                if ord != CmpOrdering::Equal {
                    return ord;
                }
            }
            va.prerelease.len().cmp(&vb.prerelease.len())
        }
    }
}
