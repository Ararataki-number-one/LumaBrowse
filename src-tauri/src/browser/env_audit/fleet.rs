//! Fleet aggregation excludes archived and trashed profiles.
use super::{
    report::audit_profile_config,
    types::{FleetAuditProfileItem, FleetAuditSummary},
};
use crate::browser::engines::DetectedEngine;
use crate::core::model::{Profile, Route, now};

pub fn audit_fleet_profiles(
    profiles: &[Profile],
    routes: &[Route],
    detected: &[DetectedEngine],
) -> FleetAuditSummary {
    let mut items = Vec::new();
    let mut sum: u64 = 0;
    let mut needs_fix_count = 0usize;
    let mut a_plus_count = 0usize;
    for p in profiles.iter().filter(|p| p.trashed == 0 && !p.archived) {
        let linked = if p.config.proxy.is_empty() {
            None
        } else {
            let p_disp = crate::network::address::proxy_display(&p.config.proxy);
            routes.iter().find(|r| {
                r.address == p.config.proxy
                    || (!p_disp.is_empty()
                        && crate::network::address::proxy_display(&r.address) == p_disp)
            })
        };
        let rep = audit_profile_config(&p.config, linked, detected, None);
        sum += u64::from(rep.score);
        if rep.fixable_count > 0 {
            needs_fix_count += 1;
        }
        if rep.grade == "A+" {
            a_plus_count += 1;
        }
        items.push(FleetAuditProfileItem {
            profile_id: p.id,
            name: p.config.name.clone(),
            score: rep.score,
            grade: rep.grade,
            fixable_count: rep.fixable_count,
        });
    }
    let total_profiles = items.len();
    let average_score = if total_profiles == 0 {
        100
    } else {
        (sum / total_profiles as u64) as u8
    };
    FleetAuditSummary {
        audited_at: now(),
        total_profiles,
        average_score,
        needs_fix_count,
        a_plus_count,
        items,
    }
}
