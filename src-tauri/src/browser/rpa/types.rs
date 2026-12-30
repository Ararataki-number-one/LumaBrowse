//! Batch request and result types shared by storage, UI and the local API.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SyncBroadcastAction {
    OpenUrl {
        url: String,
    },
    Click {
        selector: Option<String>,
        text: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Type {
        selector: String,
        text: String,
        #[serde(rename = "splitLines", default)]
        split_lines: bool,
        #[serde(default)]
        clear: Option<bool>,
        #[serde(rename = "pressEnter", default)]
        press_enter: Option<bool>,
    },
    Scroll {
        #[serde(rename = "deltaX", default)]
        delta_x: f64,
        #[serde(rename = "deltaY", default)]
        delta_y: f64,
    },
    Reload,
    History {
        delta: i32,
    },
    NewTab {
        url: String,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProfileOutcome {
    pub profile_id: u32,
    pub ok: bool,
    pub delay_ms: u64,
    pub detail: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBroadcastReport {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub elapsed_ms: u64,
    pub outcomes: Vec<SyncProfileOutcome>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RpaStep {
    OpenUrl {
        url: String,
        #[serde(rename = "waitMs", default)]
        wait_ms: Option<u64>,
    },
    Wait {
        selector: Option<String>,
        text: Option<String>,
        #[serde(rename = "timeoutMs", default)]
        timeout_ms: Option<u64>,
    },
    Click {
        selector: Option<String>,
        text: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
    },
    Type {
        selector: String,
        text: String,
        #[serde(default)]
        clear: Option<bool>,
        #[serde(rename = "pressEnter", default)]
        press_enter: Option<bool>,
    },
    Eval {
        expression: String,
    },
    Sleep {
        ms: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaMacro {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub steps: Vec<RpaStep>,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaProfileRunOutcome {
    pub profile_id: u32,
    pub ok: bool,
    pub completed_steps: usize,
    pub total_steps: usize,
    pub elapsed_ms: u64,
    pub last_result: Value,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RpaRunReport {
    pub macro_id: String,
    pub macro_name: String,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub elapsed_ms: u64,
    pub outcomes: Vec<RpaProfileRunOutcome>,
}
