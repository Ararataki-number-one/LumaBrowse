//! All cases go through the same entry registry or manifest parser used by the updater.
use super::{
    entries::EntryNames, integrity::parse_sha256sums, manifest::parse_manifest,
    types::MAX_ZIP_EXTRACTED_BYTES,
};
use crate::{core::Result, test_cases::CaseRng};
use serde_json::json;
use std::collections::HashSet;

#[test]
fn fuzz_parsers_updater() -> Result<()> {
    let mut rng = CaseRng::new(0x5505_2026_1230);
    let mut valid = EntryNames::default();
    for (name, directory) in [
        ("LumaBrowse-v5.5.0-Windows-x64/", true),
        ("LumaBrowse-v5.5.0-Windows-x64/LumaBrowse.exe", false),
        ("LumaBrowse-v5.5.0-Windows-x64/licenses/MIT.txt", false),
        ("LumaBrowse-v5.5.0-Windows-x64/licenses/", true),
    ] {
        valid.zip(name.as_bytes(), name, directory)?;
    }

    let mut paths = HashSet::new();
    for n in 0..576 {
        let leaf = format!("tool-{n}-{:08x}", rng.next_u32());
        let mut names = EntryNames::default();
        let raw = match n % 18 {
            0 => format!("app/../{leaf}.exe"),
            1 => format!("app\\{leaf}"),
            2 => format!("{}:/{leaf}", char::from(b'A' + rng.index(26) as u8)),
            3 => format!("\\\\server\\share\\{leaf}"),
            4 => format!("app/{leaf}.exe:meta"),
            5 => format!("app/{leaf}\0.txt"),
            6 => format!("/{leaf}"),
            7 => format!("app//{leaf}"),
            8 => format!("{leaf}/./app"),
            9 => format!("app/{leaf}."),
            10 => format!("{leaf}/NUL.txt"),
            11 => format!("app/{leaf} "),
            12 => format!("{leaf}/{}", "x".repeat(256 + rng.index(12))),
            13 => format!("{}{leaf}", "a/".repeat(33)),
            14 => {
                let first = format!("App/{leaf}.dll");
                names.zip(first.as_bytes(), &first, false)?;
                first.to_uppercase()
            }
            15 => {
                names.file(&leaf)?;
                format!("{leaf}/other")
            }
            16 => {
                names.file(&format!("{leaf}/child"))?;
                leaf
            }
            _ => format!("app/{leaf}"),
        };
        let mut bytes = raw.into_bytes();
        if n % 18 == 17 {
            bytes.push(0xff);
            bytes.extend(rng.bytes(8));
        }
        let decoded = String::from_utf8_lossy(&bytes);
        assert!(
            names.zip(&bytes, &decoded, false).is_err(),
            "accepted path case {n}"
        );
        assert!(paths.insert(bytes));
    }

    let hash = "1a".repeat(32);
    let good = json!({
        "version":"5.5.0", "tag":"v5.5.0",
        "downloadUrl":"https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v5.5.0/LumaBrowse-v5.5.0-Windows-x64.zip",
        "sha256":hash, "sizeBytes":1234
    });
    let parsed = parse_manifest(&good.to_string(), false)?;
    assert_eq!(parsed.version, "5.5.0");
    assert_eq!(
        parse_sha256sums(&format!("{hash} *licenses/lib.txt"))?.len(),
        1
    );
    assert!(parse_sha256sums(&format!("{hash}  a.txt\n{hash}  A.txt")).is_err());

    let mut manifests = HashSet::new();
    for n in 0..128u64 {
        let mut invalid = good.clone();
        let nonce = format!("{n:04x}{:08x}", rng.next_u32());
        match n % 8 {
            0 => invalid["sha256"] = json!(format!("{nonce}{}", "0".repeat(51))),
            1 => invalid["sha256"] = json!(format!("{nonce}{}X", "b".repeat(51))),
            2 => invalid["version"] = json!(format!("5.5.0-..{nonce}")),
            3 => invalid["tag"] = json!(format!("v5.5.0-beta.{nonce}")),
            4 => invalid["downloadUrl"] = json!(format!("https://github.com.invalid/{nonce}")),
            5 => {
                invalid["downloadUrl"] = json!(format!(
                    "https://github.com/Ararataki-number-one/LumaBrowse/%2E%2e/{nonce}.zip"
                ))
            }
            6 => {
                invalid["downloadUrl"] = json!(format!(
                    "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v5.5.0/{nonce}.zip"
                ))
            }
            _ => invalid["sizeBytes"] = json!(MAX_ZIP_EXTRACTED_BYTES + n + 1),
        }
        let text = invalid.to_string();
        assert!(
            parse_manifest(&text, false).is_err(),
            "accepted manifest case {n}"
        );
        assert!(manifests.insert(text));
    }
    assert_eq!((paths.len(), manifests.len()), (576, 128));
    println!("LUMA_FUZZ updater {}", paths.len() + manifests.len());
    Ok(())
}
