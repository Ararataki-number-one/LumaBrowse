//! Validate the editor's portable JSON without admitting unrelated profile fields.
use super::{FingerprintConfig, MAX_SAFE_INTEGER};
use crate::core::Result;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use std::collections::BTreeMap;

const FORMAT: &str = "lumabrowse-fingerprint-preset-v1";
const MAX_BYTES: usize = 64 * 1024;
const INVALID: &str = "指纹预设 JSON 格式或字段无效";

struct Fields<'a>(BTreeMap<String, &'a RawValue>);

impl<'de> Deserialize<'de> for Fields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Fields<'de>;
            fn expecting(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                fmt.write_str("a fingerprint preset")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut fields = BTreeMap::new();
                while let Some((key, value)) = map.next_entry::<String, &'de RawValue>()? {
                    if fields.len() >= 64 || fields.insert(key, value).is_some() {
                        return Err(serde::de::Error::custom(INVALID));
                    }
                }
                Ok(Fields(fields))
            }
        }
        d.deserialize_map(Visitor)
    }
}

fn fields(raw: &str) -> Result<Fields<'_>> {
    serde_json::from_str(raw).map_err(|_| INVALID.into())
}

pub(crate) fn parse(raw: &str, current: &FingerprintConfig) -> Result<FingerprintConfig> {
    if raw.len() > MAX_BYTES {
        return Err("指纹预设不能超过 64 KiB".into());
    }
    let Fields(mut top) = fields(raw.trim_start_matches('\u{feff}'))?;
    let patch = if let Some(inner) = top.remove("fingerprint") {
        if top.remove("format").is_some_and(|v| {
            serde_json::from_str::<String>(v.get()).ok().as_deref() != Some(FORMAT)
        }) || top.remove("exportedAt").is_some_and(|v| {
            !matches!(
                serde_json::from_str::<u64>(v.get()),
                Ok(0..=MAX_SAFE_INTEGER)
            )
        }) || !top.is_empty()
        {
            return Err(INVALID.into());
        }
        fields(inner.get())?.0
    } else {
        // Early exports could contain the fingerprint object directly.
        top
    };
    if !patch.contains_key("os") {
        return Err("预设缺少操作系统字段".into());
    }
    let mut value = serde_json::to_value(current)?;
    let object = value.as_object_mut().ok_or(INVALID)?;
    for (key, raw) in patch {
        let slot = object.get_mut(&key).ok_or(INVALID)?;
        *slot = serde_json::from_str(raw.get()).map_err(|_| INVALID)?;
        if slot.is_object()
            || slot.is_null()
            || matches!(slot, Value::String(s) if s.chars().any(char::is_control))
        {
            return Err(INVALID.into());
        }
    }
    let mut fp: FingerprintConfig = serde_json::from_value(value).map_err(|_| INVALID)?;
    if fp.seed > MAX_SAFE_INTEGER {
        return Err("预设种子超出安全整数范围".into());
    }
    // Do not carry machine identifiers between profiles, including v1 exports.
    fp.clear_ips();
    fp.device_name.clear();
    fp.mac_address.clear();
    fp.normalize()?;
    Ok(fp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_preset_uses_known_fields_and_strips_machine_identifiers() -> Result<()> {
        let original = FingerprintConfig {
            seed: 42,
            device_name: "fixture".into(),
            mac_address: "02:01:02:03:04:05".into(),
            webrtc_public_ip: "192.0.2.1".into(),
            webrtc_local_ip: "192.0.2.2".into(),
            ..Default::default()
        };
        let good = serde_json::json!({"format":FORMAT,"exportedAt":123,"fingerprint":original});
        let imported = parse(&good.to_string(), &FingerprintConfig::default())?;
        assert_eq!(imported.seed, 42);
        assert!(imported.device_name.is_empty() && imported.mac_address.is_empty());
        assert!(imported.webrtc_public_ip.is_empty() && imported.webrtc_local_ip.is_empty());
        let partial = parse(r#"{"os":"windows","seed":777888999}"#, &original)?;
        assert_eq!(partial.seed, 777888999);
        assert_eq!(partial.timezone, original.timezone);
        assert_eq!(original.device_name, "fixture");
        for bad in [
            r#"{"os":"windows","os":"linux"}"#,
            r#"{"os":"windows","proxy":"invalid"}"#,
            r#"{"os":"windows","__proto__":{}}"#,
            r#"{"os":"windows","seed":9007199254740992}"#,
            r#"{"fingerprint":{"os":"windows","seed":1,"seed":2}}"#,
            r#"{"fingerprint":{"os":"windows"},"format":"other"}"#,
            r#"{"fingerprint":{"os":"windows"},"account":{}}"#,
        ] {
            assert!(parse(bad, &original).is_err());
        }
        Ok(())
    }
}
