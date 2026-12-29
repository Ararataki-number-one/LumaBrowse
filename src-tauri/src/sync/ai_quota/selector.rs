use super::types::AiAccountEntry;
use super::types::Pool;
use std::cmp::Reverse;

pub(super) fn choices(p: &mut Pool, path: &str, model: Option<&str>) -> Vec<AiAccountEntry> {
    p.refresh_status();
    let candidates: Vec<_> = ranked(p, path, model).into_iter().cloned().collect();
    if p.strategy == "round_robin" && !candidates.is_empty() {
        p.cursor = p.cursor.wrapping_add(1);
    }
    candidates
}

/// Previewing the next route must neither clone credentials nor advance the cursor.
pub(super) fn ranked<'a>(p: &'a Pool, path: &str, model: Option<&str>) -> Vec<&'a AiAccountEntry> {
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
        .filter(|a| a.ready() && accepts(a))
        .collect();
    if let Some(primary) = primary
        && list.iter().any(|a| a.group == primary.group)
    {
        list.retain(|a| a.group == primary.group);
    }
    list.sort_by_key(|a| a.priority);
    if !list.is_empty() {
        match p.strategy.as_str() {
            "health_weighted" => {
                list.sort_by_key(|a| (Reverse(a.health_score()), a.priority, a.latency_ms()))
            }
            "highest_quota" => list.sort_by(|a, b| {
                b.remaining
                    .partial_cmp(&a.remaining)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            "round_robin" => {
                let index = p.cursor % list.len();
                list.rotate_left(index);
            }
            _ => list.sort_by_key(|a| a.id != p.active),
        }
    }
    list
}
