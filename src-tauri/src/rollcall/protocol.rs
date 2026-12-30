//! Evening roll-call HTTP protocol, init parsing, location pool/jitter, vacation check,
//! and check-in / probe orchestration.
//!
//! Protocol logic adapted with MIT attribution from `Mahiroa/fzu-auto-checkin`.

use super::crypto::{encode_param, encrypt_params};
use super::model::{
    CampusHit, DEFAULT_BASE_URL, DEFAULT_JITTER_RADIUS_M, ResolvedPlace, RollCallConfig,
    normalize_actual_location,
};
use chrono::{DateTime, FixedOffset, NaiveDate, Timelike, Utc};
use reqwest::Client;
use serde::Serialize;
use serde_json::{Map, Value};
use std::time::Duration;

const API_PREFIX: &str = "/livecloud/project/fzu/attn";
const UA_ATTN: &str = "Mozilla/5.0 (Linux; Android 13) AppleWebKit/537.36 \
    Chrome/120 Mobile Safari/537.36";
const JITTER_MAX_ATTEMPTS: usize = 3;
const DEFAULT_LATE_LINE: &str = "23:59";
const EMPTY_RANGE_JSON: &str = r#"{"range":[],"mapType":"amap"}"#;

#[derive(Clone, Debug, PartialEq)]
pub enum ProtocolError {
    TokenRejected(String),
    OutOfRange(String),
    NoPlan(String),
    Other(String),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TokenRejected(m) | Self::OutOfRange(m) | Self::NoPlan(m) | Self::Other(m) => {
                f.write_str(m)
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParsedPlan {
    pub start: String,
    pub end: String,
    pub late_line: String,
    pub fstate: String,
    pub checked: bool,
    pub has_plan: bool,
    pub campus_default: String,
    pub coll_unit: String,
    pub way: i64,
    pub polygon_count: usize,
    pub range_json: String,
}

#[derive(Serialize)]
struct CheckPayload<'a> {
    #[serde(rename = "mapType")]
    map_type: &'a str,
    longitude: f64,
    latitude: f64,
    range: &'a str,
}

#[derive(Serialize)]
struct ClockInPayload<'a> {
    campus: &'a str,
    lon: f64,
    lat: f64,
    #[serde(rename = "startTime")]
    start_time: &'a str,
    #[serde(rename = "endTime")]
    end_time: &'a str,
    #[serde(rename = "actualLocation")]
    actual_location: &'a str,
    #[serde(rename = "caIsNo")]
    ca_is_no: &'a str,
    #[serde(rename = "collUnit")]
    coll_unit: &'a str,
    way: i64,
    #[serde(rename = "isLate")]
    is_late: i64,
}

#[derive(Serialize)]
struct FPositionPayload<'a> {
    range: &'a [Value],
    #[serde(rename = "mapType")]
    map_type: &'a str,
}

pub struct CheckinOutcome {
    pub place: ResolvedPlace,
    pub jittered: bool,
    pub campus: String,
    pub is_late: bool,
}

pub struct RollCallHttpClient {
    http: Client,
    base_url: String,
    token: String,
}

impl RollCallHttpClient {
    pub fn new(base_url: Option<&str>, token: String) -> Result<Self, ProtocolError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| ProtocolError::Other(format!("初始化 HTTP 客户端失败: {e}")))?;
        Ok(Self {
            http,
            base_url: base_url
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_BASE_URL)
                .to_owned(),
            token,
        })
    }

    fn api_url(&self, action: &str) -> String {
        let base = self.base_url.trim_end_matches('/');
        if base.ends_with(API_PREFIX) {
            format!("{base}/{action}")
        } else {
            format!("{base}{API_PREFIX}/{action}")
        }
    }

    pub async fn init(&self) -> Result<Map<String, Value>, ProtocolError> {
        let url = self.api_url("init.action");
        let resp = self
            .http
            .post(&url)
            .header("User-Agent", UA_ATTN)
            .header("token", &self.token)
            .header("Content-Type", "application/json")
            .body("{}")
            .send()
            .await
            .map_err(|e| ProtocolError::Other(format!("init 请求失败: {e}")))?;
        let data = self.parse_envelope("init", resp).await?;
        Ok(match data {
            Value::Object(m) => m,
            _ => Map::new(),
        })
    }

    pub async fn server_time_ms(&self) -> Result<i64, ProtocolError> {
        let data = self
            .enc_get("currentTimestamp.action", &serde_json::json!({}))
            .await?;
        if let Some(obj) = data.as_object()
            && let Some(ms) = obj.get("timestamp").and_then(value_to_millis)
        {
            return Ok(ms);
        }
        if let Some(ms) = value_to_millis(&data) {
            return Ok(ms);
        }
        Err(ProtocolError::Other(format!(
            "currentTimestamp 响应无有效时间戳: {}",
            truncate_str(&data.to_string(), 160)
        )))
    }

    pub async fn check(
        &self,
        lon: f64,
        lat: f64,
        range_json: &str,
    ) -> Result<Vec<CampusHit>, ProtocolError> {
        let range = if range_json.trim().is_empty() {
            EMPTY_RANGE_JSON
        } else {
            range_json.trim()
        };
        let payload = CheckPayload {
            map_type: "amap",
            longitude: lon,
            latitude: lat,
            range,
        };
        let data = self.enc_get("check.action", &payload).await?;
        Ok(parse_campuses(&data))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn clock_in(
        &self,
        campus: &str,
        lon: f64,
        lat: f64,
        start_time: &str,
        end_time: &str,
        actual_location: &str,
        coll_unit: &str,
        way: i64,
        is_late: bool,
    ) -> Result<Map<String, Value>, ProtocolError> {
        let payload = ClockInPayload {
            campus,
            lon,
            lat,
            start_time,
            end_time,
            actual_location,
            ca_is_no: "0",
            coll_unit,
            way,
            is_late: if is_late { 1 } else { 0 },
        };
        let data = self.enc_get("clockIn.action", &payload).await?;
        Ok(match data {
            Value::Object(m) => m,
            _ => Map::new(),
        })
    }

    async fn enc_get<T: Serialize>(
        &self,
        action: &str,
        payload: &T,
    ) -> Result<Value, ProtocolError> {
        let cipher = encrypt_params(payload)
            .map_err(|e| ProtocolError::Other(format!("{action} 参数加密失败: {e}")))?;
        let url = format!("{}?param={}", self.api_url(action), encode_param(&cipher));
        let resp = self
            .http
            .get(&url)
            .header("User-Agent", UA_ATTN)
            .header("token", &self.token)
            .send()
            .await
            .map_err(|e| ProtocolError::Other(format!("{action} 请求失败: {e}")))?;
        self.parse_envelope(action, resp).await
    }

    async fn parse_envelope(
        &self,
        op: &str,
        resp: reqwest::Response,
    ) -> Result<Value, ProtocolError> {
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ProtocolError::Other(format!("{op} 读取响应失败: {e}")))?;
        let limited = if bytes.len() > 1024 * 1024 {
            &bytes[..1024 * 1024]
        } else {
            &bytes[..]
        };
        let text = String::from_utf8_lossy(limited);
        if !status.is_success() {
            if looks_like_html(&text) {
                return Err(ProtocolError::TokenRejected(format!(
                    "上游拒绝了当前 token：{op} HTTP {}，{}",
                    status.as_u16(),
                    html_summary(&text)
                )));
            }
            return Err(ProtocolError::Other(format!(
                "{op} HTTP {}: {}",
                status.as_u16(),
                truncate_str(&text, 240)
            )));
        }
        let val: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                if looks_like_html(&text) {
                    return Err(ProtocolError::TokenRejected(format!(
                        "上游拒绝了当前 token：{op} 返回 HTML 页面，{}",
                        html_summary(&text)
                    )));
                }
                return Err(ProtocolError::Other(format!(
                    "{op} 响应不是 JSON: {}",
                    truncate_str(&text, 240)
                )));
            }
        };
        let ok_flag = val.get("success").and_then(Value::as_bool).unwrap_or(false);
        let code_ok = val.get("code").map(value_is_one).unwrap_or(false);
        if !ok_flag || !code_ok {
            let msg = val
                .get("msg")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| truncate_str(&text, 240));
            return Err(ProtocolError::Other(format!("{op} 失败: {msg}")));
        }
        Ok(val.get("data").cloned().unwrap_or(Value::Null))
    }
}

pub fn parse_init(init: &Map<String, Value>) -> Result<ParsedPlan, ProtocolError> {
    let user = object_field(init, "userData")?;
    let params = object_field(init, "paramsData")?;
    let fstate = user
        .and_then(|u| scalar_str(u.get("FState")))
        .unwrap_or_default();
    let checked = fstate == "SUCCESS" || fstate == "已签到";
    let start = params
        .and_then(|p| scalar_str(p.get("FStartTime")))
        .unwrap_or_default();
    let end = params
        .and_then(|p| scalar_str(p.get("FEndTime")))
        .unwrap_or_default();
    let late_line = params
        .and_then(|p| scalar_str(p.get("FLateTime")))
        .unwrap_or_default();
    let campus_default = user
        .and_then(|u| scalar_str(u.get("FDefaultCampus")))
        .unwrap_or_default();
    let coll_unit = user
        .and_then(|u| scalar_str(u.get("FCollUnit")))
        .unwrap_or_default();
    let way = user
        .and_then(|u| u.get("FWay"))
        .and_then(value_to_i64)
        .unwrap_or(1);
    let school = init
        .get("schoolData")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let (polygons, map_type) = collect_polygons_and_map_type(school);
    let range_json = serde_json::to_string(&FPositionPayload {
        range: &polygons,
        map_type: &map_type,
    })
    .unwrap_or_else(|_| EMPTY_RANGE_JSON.to_owned());

    Ok(ParsedPlan {
        start,
        end,
        late_line,
        fstate,
        checked,
        has_plan: !school.is_empty(),
        campus_default,
        coll_unit,
        way,
        polygon_count: polygons.len(),
        range_json,
    })
}

pub fn resolve_location<F: FnMut() -> f64>(
    cfg: &RollCallConfig,
    draw: &mut F,
) -> Result<ResolvedPlace, ProtocolError> {
    if !cfg.locations.is_empty() {
        let mut cands = Vec::with_capacity(cfg.locations.len());
        let mut total = 0.0;
        for (i, item) in cfg.locations.iter().enumerate() {
            let lon = parse_coord(&item.longitude, &format!("locations[{i}].longitude"))?;
            let lat = parse_coord(&item.latitude, &format!("locations[{i}].latitude"))?;
            let weight = if item.weight.is_finite() && item.weight > 0.0 {
                item.weight
            } else {
                1.0
            };
            total += weight;
            cands.push((i, lon, lat, weight, item.actual_location.as_str()));
        }
        let target = clamp01(draw()) * total;
        let mut cursor = 0.0;
        let mut chosen_idx = cands.len().saturating_sub(1);
        for (idx, cand) in cands.iter().enumerate() {
            cursor += cand.3;
            if target < cursor {
                chosen_idx = idx;
                break;
            }
        }
        let (orig_i, lon, lat, _, text) = cands[chosen_idx];
        let fallback = normalize_actual_location(&cfg.actual_location);
        let loc_text = normalize_actual_location(text);
        return Ok(ResolvedPlace {
            lon,
            lat,
            actual_location: if loc_text.is_empty() {
                fallback
            } else {
                loc_text
            },
            label: format!("locations[{orig_i}]"),
        });
    }
    let lon = parse_coord(&cfg.longitude, "longitude")?;
    let lat = parse_coord(&cfg.latitude, "latitude")?;
    Ok(ResolvedPlace {
        lon,
        lat,
        actual_location: normalize_actual_location(&cfg.actual_location),
        label: "single".into(),
    })
}

pub fn jitter_radius_m(cfg: &RollCallConfig) -> f64 {
    let v = cfg.location_jitter_m;
    if !v.is_finite() || v < 0.0 {
        DEFAULT_JITTER_RADIUS_M
    } else {
        v
    }
}

pub fn jitter_location<F: FnMut() -> f64>(
    lon: f64,
    lat: f64,
    radius_m: f64,
    draw: &mut F,
) -> (f64, f64) {
    if !radius_m.is_finite() || radius_m <= 0.0 {
        return (lon, lat);
    }
    let u1 = clamp01(draw());
    let u2 = clamp01(draw());
    let r = radius_m * u1.sqrt();
    let theta = std::f64::consts::TAU * u2;
    let north_m = r * theta.cos();
    let east_m = r * theta.sin();
    let phi = lat.to_radians();
    let m_per_lat = 111_132.92 - 559.82 * (2.0 * phi).cos() + 1.175 * (4.0 * phi).cos();
    let m_per_lon = (111_412.84 * phi.cos() - 93.5 * (3.0 * phi).cos()).max(1e-9);
    (lon + east_m / m_per_lon, lat + north_m / m_per_lat)
}

pub fn cst_now() -> DateTime<FixedOffset> {
    let offset = FixedOffset::east_opt(8 * 3600).unwrap_or_else(|| {
        FixedOffset::east_opt(0).unwrap_or(DateTime::UNIX_EPOCH.fixed_offset().offset().to_owned())
    });
    Utc::now().with_timezone(&offset)
}

pub fn matched_vacation(cfg: &RollCallConfig, today: NaiveDate) -> Option<String> {
    for r in &cfg.skip_ranges {
        let Ok(start) = NaiveDate::parse_from_str(r.start.trim(), "%Y-%m-%d") else {
            continue;
        };
        let Ok(end) = NaiveDate::parse_from_str(r.end.trim(), "%Y-%m-%d") else {
            continue;
        };
        if start > end {
            continue;
        }
        if today >= start && today <= end {
            let name = r.name.trim();
            return Some(if name.is_empty() {
                format!("{} ~ {}", r.start.trim(), r.end.trim())
            } else {
                name.to_owned()
            });
        }
    }
    None
}

pub async fn do_checkin<F, L>(
    client: &RollCallHttpClient,
    cfg: &RollCallConfig,
    plan: &ParsedPlan,
    draw: &mut F,
    mut log: L,
) -> Result<CheckinOutcome, ProtocolError>
where
    F: FnMut() -> f64,
    L: FnMut(String),
{
    if plan.polygon_count == 0 {
        return Err(ProtocolError::NoPlan(
            "当天没有晚点名计划（schoolData 为空）".into(),
        ));
    }
    let place = resolve_location(cfg, draw)?;
    if place.label != "single" {
        log(format!(
            "位置池抽中 {}：{}",
            place.label,
            if place.actual_location.is_empty() {
                "（无文案）"
            } else {
                &place.actual_location
            }
        ));
    }
    let radius = jitter_radius_m(cfg);
    let mut lon = place.lon;
    let mut lat = place.lat;
    let mut matched = Vec::new();
    let mut jittered = false;

    if radius > 0.0 {
        for attempt in 1..=JITTER_MAX_ATTEMPTS {
            let (jlon, jlat) = jitter_location(place.lon, place.lat, radius, draw);
            let hits = client.check(jlon, jlat, &plan.range_json).await?;
            if !hits.is_empty() {
                lon = jlon;
                lat = jlat;
                matched = hits;
                jittered = true;
                break;
            }
            log(format!("第 {attempt} 次随机抖动点落在围栏外，重新取点…"));
        }
    }
    if matched.is_empty() {
        if radius > 0.0 {
            log("抖动点均未命中围栏，自动回退至配置基准坐标。".into());
        }
        let hits = client.check(place.lon, place.lat, &plan.range_json).await?;
        if hits.is_empty() {
            return Err(ProtocolError::OutOfRange(format!(
                "定位校验未命中任何校区（基准坐标 {:.5}, {:.5}）",
                place.lon, place.lat
            )));
        }
        lon = place.lon;
        lat = place.lat;
        matched = hits;
        jittered = false;
    }

    let cst = cst_now();
    let now_for_late = match client.server_time_ms().await {
        Ok(ms) => DateTime::from_timestamp_millis(ms)
            .map(|dt| dt.with_timezone(cst.offset()))
            .unwrap_or(cst),
        Err(e) => {
            log(format!("服务器时间获取失败，回退本机北京时间判定迟到: {e}"));
            cst
        }
    };
    let late_line = if !plan.late_line.trim().is_empty() {
        plan.late_line.trim()
    } else if !plan.end.trim().is_empty() {
        plan.end.trim()
    } else {
        DEFAULT_LATE_LINE
    };
    let is_late = is_late_at(now_for_late.hour(), now_for_late.minute(), late_line);

    let campus = matched
        .first()
        .map(|c| c.id.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(plan.campus_default.trim())
        .to_owned();

    client
        .clock_in(
            &campus,
            lon,
            lat,
            &plan.start,
            &plan.end,
            &place.actual_location,
            &plan.coll_unit,
            plan.way,
            is_late,
        )
        .await?;

    let mut reported = place;
    reported.lon = lon;
    reported.lat = lat;
    Ok(CheckinOutcome {
        place: reported,
        jittered,
        campus,
        is_late,
    })
}

pub fn parse_clock_hm(text: &str) -> Option<(u32, u32)> {
    let cleaned = text.trim().replace('：', ":").replace(' ', "");
    let mut parts = cleaned.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if h <= 24 && m <= 59 {
        Some((h, m))
    } else {
        None
    }
}

pub fn is_late_at(hour: u32, minute: u32, late_line: &str) -> bool {
    let Some((lh, lm)) = parse_clock_hm(late_line) else {
        return false;
    };
    hour * 60 + minute > lh * 60 + lm
}

fn parse_coord(raw: &str, name: &str) -> Result<f64, ProtocolError> {
    let trimmed = raw.trim();
    let v: f64 = trimmed.parse().map_err(|_| {
        ProtocolError::Other(format!("坐标 {name} 未配置或格式非法（当前值：{trimmed:?}），请先在地图选点或填写高德 GCJ-02 坐标"))
    })?;
    if !v.is_finite() {
        return Err(ProtocolError::Other(format!("坐标 {name} 非有限数值")));
    }
    Ok(v)
}

fn clamp01(u: f64) -> f64 {
    if !u.is_finite() || u < 0.0 {
        0.0
    } else if u >= 1.0 {
        0.999_999_999_999_999_9
    } else {
        u
    }
}

fn collect_polygons_and_map_type(school: &[Value]) -> (Vec<Value>, String) {
    let mut polygons = Vec::new();
    let mut map_type = String::new();
    for item in school {
        let Some(pos) = item.as_object().and_then(|o| o.get("FPosition")) else {
            continue;
        };
        let parsed: Option<Value> = match pos {
            Value::String(s) => serde_json::from_str(s).ok(),
            Value::Object(_) => Some(pos.clone()),
            _ => None,
        };
        if let Some(obj) = parsed.as_ref().and_then(Value::as_object) {
            if map_type.is_empty()
                && let Some(mt) = obj.get("mapType").and_then(Value::as_str).map(str::trim)
                && !mt.is_empty()
            {
                map_type = mt.to_owned();
            }
            if let Some(arr) = obj.get("range").and_then(Value::as_array) {
                polygons.extend(arr.iter().cloned());
            }
        }
    }
    if map_type.is_empty() {
        map_type = "amap".into();
    }
    (polygons, map_type)
}

fn object_field<'a>(
    m: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a Map<String, Value>>, ProtocolError> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(o)) => Ok(Some(o)),
        Some(_) => Err(ProtocolError::Other(format!(
            "init.{key} 不是对象，上游接口结构可能已变化"
        ))),
    }
}

fn scalar_str(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Null => None,
        Value::String(s) => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn value_to_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f as i64)),
        _ => None,
    }
}

fn value_to_millis(v: &Value) -> Option<i64> {
    let ms = value_to_i64(v)?;
    (ms > 0).then_some(ms)
}

fn value_is_one(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.as_f64().is_some_and(|f| (f - 1.0).abs() < f64::EPSILON),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .is_ok_and(|f| (f - 1.0).abs() < f64::EPSILON),
        _ => false,
    }
}

fn parse_campuses(v: &Value) -> Vec<CampusHit> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            Some(CampusHit {
                id: scalar_str(obj.get("id")).unwrap_or_default(),
                name: scalar_str(obj.get("name")).unwrap_or_default(),
            })
        })
        .collect()
}

pub fn looks_like_html(body: &str) -> bool {
    let trimmed = body.trim_start_matches('\u{feff}').trim_start();
    if !trimmed.starts_with('<') {
        return false;
    }
    let head = trimmed
        .chars()
        .take(64)
        .collect::<String>()
        .to_ascii_lowercase();
    head.starts_with("<!doctype")
        || head.starts_with("<html")
        || head.starts_with("<?xml")
        || head.starts_with("<head")
        || head.starts_with("<meta")
}

pub fn html_summary(body: &str) -> String {
    let lower = body.to_ascii_lowercase();
    if let Some(i) = lower.find("<title")
        && let Some(rel_gt) = lower[i..].find('>')
    {
        let start = i + rel_gt + 1;
        if let Some(rel_end) = lower[start..].find("</title>") {
            let title = body[start..start + rel_end]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !title.is_empty() {
                return format!("页面标题「{title}」");
            }
        }
    }
    "HTML 错误页".into()
}

pub fn truncate_str(text: &str, max_bytes: usize) -> String {
    let t = text.trim();
    if t.is_empty() {
        return "（空响应体）".into();
    }
    if t.len() <= max_bytes {
        return t.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !t.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…（共 {} 字节）", &t[..end], t.len())
}
