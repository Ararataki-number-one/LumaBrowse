use super::types::AiAccountEntry;
use super::types::Pool;

pub(super) fn choices(p: &mut Pool, path: &str, model: Option<&str>) -> Vec<AiAccountEntry> {
    for a in &mut p.accounts {
        a.revive();
    }
    let accepts = |a: &AiAccountEntry| {
        !a.web() && a.supports(model) && ((path == "/v1/messages") == (a.provider == "anthropic"))
    };
    let primary = p
        .accounts
        .iter()
        .find(|a| a.enabled && a.id == p.active && accepts(a))
        .or_else(|| {
            p.accounts
                .iter()
                .filter(|a| a.enabled && accepts(a))
                .min_by_key(|a| a.priority)
        });
    let mut list: Vec<_> = p
        .accounts
        .iter()
        .filter(|a| a.ready() && accepts(a) && primary.is_some_and(|b| b.group == a.group))
        .cloned()
        .collect();
    list.sort_by_key(|a| a.priority);
    if !list.is_empty() {
        match p.strategy.as_str() {
            "highest_quota" => list.sort_by(|a, b| {
                b.remaining
                    .partial_cmp(&a.remaining)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            "round_robin" => {
                let index = p.cursor % list.len();
                list.rotate_left(index);
                p.cursor = p.cursor.wrapping_add(1);
            }
            _ => list.sort_by_key(|a| a.id != p.active),
        }
    }
    list
}
