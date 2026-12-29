//! Serializable profile, fleet and geolocation reports shared with the desktop API.
use serde::Serialize;

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoAlignReport {
    pub profile_id: u32,
    pub source: String,
    pub exit_ip: String,
    pub country_code: String,
    pub timezone: String,
    pub languages: Vec<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub webrtc_mode: String,
    pub snapshot_id: Option<String>,
    pub changed_fields: Vec<String>,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentAuditItem {
    pub id: String,
    pub category: String,
    pub title: String,
    pub status: String, // "pass" | "warn" | "fail"
    pub score: u8,
    pub max_score: u8,
    pub detail: String,
    pub fix_hint: String,
    pub auto_fixable: bool,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentAuditReport {
    pub audited_at: u64,
    pub score: u8,
    pub grade: String,
    pub summary: String,
    pub live_verified: bool,
    pub fixable_count: usize,
    pub checks: Vec<EnvironmentAuditItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetAuditProfileItem {
    pub profile_id: u32,
    pub name: String,
    pub score: u8,
    pub grade: String,
    pub fixable_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetAuditSummary {
    pub audited_at: u64,
    pub total_profiles: usize,
    pub average_score: u8,
    pub needs_fix_count: usize,
    pub a_plus_count: usize,
    pub items: Vec<FleetAuditProfileItem>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetAutoFixReport {
    pub fixed_profiles: usize,
    pub total_fixes_applied: usize,
    pub snapshots_created: usize,
    pub before_average_score: u8,
    pub after_average_score: u8,
    pub summary: FleetAuditSummary,
}
