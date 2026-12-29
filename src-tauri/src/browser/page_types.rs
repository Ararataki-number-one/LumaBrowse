use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OpenUrlArgs {
    pub url: String,
    pub target_id: Option<String>,
    pub wait_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReadDomArgs {
    pub selector: Option<String>,
    pub target_id: Option<String>,
    pub max_chars: Option<usize>,
    pub max_elements: Option<usize>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClickArgs {
    #[serde(rename = "ref", alias = "refId")]
    pub ref_id: Option<String>,
    pub selector: Option<String>,
    pub text: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub target_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TypeArgs {
    #[serde(rename = "ref", alias = "refId")]
    pub ref_id: Option<String>,
    pub selector: Option<String>,
    pub text: String,
    pub clear: Option<bool>,
    pub press_enter: Option<bool>,
    pub target_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WaitArgs {
    pub selector: Option<String>,
    pub text: Option<String>,
    pub timeout_ms: Option<u64>,
    pub target_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EvalArgs {
    pub expression: String,
    pub target_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SnapshotArgs {
    pub selector: Option<String>,
    pub max_elements: Option<usize>,
    pub max_chars: Option<usize>,
    pub target_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WaitIdleArgs {
    pub quiet_ms: Option<u64>,
    pub timeout_ms: Option<u64>,
    pub target_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RecoverArgs {
    pub url: Option<String>,
    pub target_id: Option<String>,
}
