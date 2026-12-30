//! Synthetic negative examples at each production import boundary.
use super::{
    bundle::commit_lpenv_bundle,
    crypto::{decode_payload, decrypt_lpenv_bundle, parse_bundle_json},
    types::{BUNDLE_SCHEMA_V2, ENV_SCHEMA_V2, LpenvBundle},
};
use crate::core::{limits::MAX_PROFILES, model::Library};
use crate::sync::node::SyncResult;
use crate::test_cases::CaseRng;
use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};
use std::{collections::HashSet, io::Write};

fn compress(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn fixture(index: usize) -> Value {
    json!({
        "schema": BUNDLE_SCHEMA_V2,
        "exportedAtMs": index,
        "environments": [{
            "schema": ENV_SCHEMA_V2,
            "syncUuid": format!("a044bc7a-7c0e-4b19-a85b-{index:012x}"),
            "updatedAtMs": 11,
            "revision": 1,
            "identity": {"name":"local"},
            "fingerprints": {},
        }]
    })
}

#[test]
fn fuzz_parsers_lpenv() {
    let mut rng = CaseRng::new(0x55_01_9f_b8_d2);
    let mut seen = HashSet::new();
    let valid = serde_json::to_vec(&fixture(1)).unwrap();
    assert_eq!(
        decode_payload(&compress(&valid))
            .unwrap()
            .environments
            .len(),
        1
    );
    for index in 0..640 {
        let mut input = fixture(index);
        let n = 8 + rng.index(64);
        let noise = rng.bytes(n);
        let (bytes, result): (Vec<u8>, SyncResult<LpenvBundle>) = match index % 10 {
            0..=2 => {
                // Exercise the normal age wrapper with deliberately malformed
                // binary headers and incomplete armor. No real key is used.
                let header = match index % 10 {
                    0 => format!("not-an-envelope-{index}\n"),
                    1 => format!("-----BEGIN AGE ENCRYPTED FILE-----\n!{index}*"),
                    _ => format!("age-encryption.org/v1\ninvalid-stanza-{index}\n"),
                };
                let mut raw = header.into_bytes();
                raw.extend(noise);
                let result = decrypt_lpenv_bundle(&raw, Some("fixture-only"), None);
                (raw, result)
            }
            3..=5 => {
                let mut raw = compress(&serde_json::to_vec(&input).unwrap());
                match index % 10 {
                    3 => raw.truncate(raw.len() - 1 - rng.index(6)),
                    4 => {
                        let bad = raw.len() - 1 - rng.index(8);
                        raw[bad] ^= 1;
                    }
                    _ => raw.extend(noise),
                }
                let result = decode_payload(&raw);
                (raw, result)
            }
            _ => {
                let raw = match index % 10 {
                    6 => {
                        let mut bytes = format!("{{\"id\":{index},\"bad\":\"").into_bytes();
                        bytes.push(0xff);
                        bytes.extend(noise);
                        bytes.extend_from_slice(b"\"}");
                        bytes
                    }
                    7 => {
                        let depth = 70 + rng.index(96);
                        format!(
                            "{{\"n\":{index},\"data\":{}0{}}}",
                            "[".repeat(depth),
                            "]".repeat(depth)
                        )
                        .into_bytes()
                    }
                    8 => {
                        let mut other = input["environments"][0].clone();
                        let duplicate = other["syncUuid"].as_str().unwrap().to_ascii_uppercase();
                        other["syncUuid"] = json!(duplicate);
                        input["environments"].as_array_mut().unwrap().push(other);
                        serde_json::to_vec(&input).unwrap()
                    }
                    _ => {
                        let env = &mut input["environments"][0];
                        match rng.index(4) {
                            0 => env["schema"] = json!("unknown"),
                            1 => env["revision"] = json!(-1),
                            2 => env["syncUuid"] = json!(format!("missing-{index}")),
                            _ => env["identity"]["tags"] = json!({"not":"array"}),
                        }
                        serde_json::to_vec(&input).unwrap()
                    }
                };
                let result = parse_bundle_json(&raw);
                (raw, result)
            }
        };
        assert!(result.is_err(), "invalid fixture {index} was accepted");
        assert!(seen.insert(bytes), "duplicate fixture {index}");
    }
    assert_eq!(seen.len(), 640);
    println!("LUMA_FUZZ lpenv {}", seen.len());
}

#[test]
fn bundle_shape_and_selection_are_checked_before_mutation() -> SyncResult<()> {
    // Count limits must apply even to cheap JSON records, before DTO expansion.
    let huge = json!({"environments": vec![Value::Null; MAX_PROFILES + 1]});
    assert!(super::shape::check(&serde_json::to_vec(&huge)?).is_err());
    assert!(super::shape::check(br#"{"notAnEnv":"[ { ] } \" \\"}"#).is_ok());
    let mut value = fixture(4);
    value["environments"][0]["revision"] = json!("private-value");
    let reason = parse_bundle_json(&serde_json::to_vec(&value)?)
        .unwrap_err()
        .to_string();
    assert!(!reason.contains("private-value"));
    let bundle = parse_bundle_json(&serde_json::to_vec(&fixture(4))?)?;
    let mut library = Library::empty();
    for bad in ["  ", "not-selected", &"a".repeat(129)] {
        assert!(commit_lpenv_bundle(&mut library, &bundle, &[bad.to_owned()]).is_err());
        assert!(library.profiles.is_empty());
    }
    let selected = bundle.environments[0].sync_uuid.to_ascii_uppercase();
    assert_eq!(
        commit_lpenv_bundle(&mut library, &bundle, &[selected])?
            .0
            .created_profiles,
        1
    );
    Ok(())
}

#[test]
fn export_budget_counts_escaped_data_without_buffering_it() -> SyncResult<()> {
    let mut value = fixture(5);
    value["environments"][0]["identity"]["note"] = json!("\\\r\n\"管理");
    let bundle = parse_bundle_json(&serde_json::to_vec(&value)?)?;
    let env = &bundle.environments[0];
    let bytes = serde_json::to_vec(env)?;
    let mut budget = super::export::EnvironmentBudget::default();
    let padding = [0u8; 4096];
    let mut left = super::types::MAX_LPENV_RAW_JSON_BYTES - bytes.len();
    while left > 0 {
        let n = padding.len().min(left);
        budget.write_all(&padding[..n])?;
        left -= n;
    }
    budget.account(env)?;
    assert!(budget.account(env).is_err());
    Ok(())
}
