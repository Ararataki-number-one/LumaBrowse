//! Local fixtures only. A valid control accompanies both importers so that
//! an implementation that always rejects cannot pass these tests.
use super::{
    cookies,
    fingerprint::{FingerprintConfig, preset},
};
use crate::test_cases::CaseRng;
use std::collections::HashSet;

#[test]
fn fuzz_parsers_imports() {
    let mut rng = CaseRng::new(0x5500_c00c);
    let mut fixtures = HashSet::new();
    let fp = FingerprintConfig {
        seed: 123,
        ..Default::default()
    };
    let host = "fixture.invalid";
    assert_eq!(
        cookies::parse("one=value; two=value", host)
            .unwrap()
            .1
            .len(),
        2
    );
    assert_eq!(preset::parse(r#"{"os":"windows"}"#, &fp).unwrap().seed, 123);

    for i in 0..640 {
        let id = format!("k{i}x{}", rng.next_u32());
        let cookie = match i % 16 {
            0 => format!(
                "[{{\"name\":\"{id}\",\"domain\":\"{host}\",\"value\":\"x\",\"expires\":1e999}}]"
            ),
            1 => format!("{host}\tTRUE\t/\tFALSE\t9223372036854775808\t{id}\tvalue"),
            2 => format!("{host}\tTRUE\t/\tFALSE\t0\t{id}"),
            3 => format!("{host}\tTRUE\t/\tFALSE\t0\t{id}\textra\tvalue"),
            4 => format!("{host}\tMAYBE\t/\tFALSE\t0\t{id}\tvalue"),
            5 => format!("{host}\tFALSE\tbad\tFALSE\t0\t{id}\tvalue"),
            6 => format!("{host}\tFALSE\t/\tFALSE\t-{}\t{id}\tvalue", i + 2),
            7 => format!(r#"[{{"name":"{id}","value":"x","domain":"{host}","expires":NaN}}]"#),
            8 => format!(r#"[{{"name":"{id}","value":"x","domain":"{host}","expires":1e30}}]"#),
            9 => {
                format!(r#"[{{"name":"{id}","value":"x","domain":"{host}","sameSite":"invalid"}}]"#)
            }
            10 => format!(r#"[{{"name":"{id}","value":"x","domain":".-invalid.{host}"}}]"#),
            11 => format!(r#"[{{"name":"{id}","value":"x","domain":"{host}"}}][]"#),
            12 => format!("{id}=a\0b"),
            13 => format!("{id}=a; missing-value"),
            14 => format!("{id}={}", "x".repeat(16 * 1024 + rng.index(80))),
            _ => format!("{id}=v;{}", "n=v;".repeat(2000 + rng.index(5))),
        };
        assert!(cookies::parse(&cookie, host).is_err(), "cookie {i}");
        assert!(fixtures.insert(cookie));

        let raw = match i % 16 {
            0 => format!(r#"{{"os":"{id}"}}"#),
            1 => format!(r#"{{"os":"windows","seed":"{id}"}}"#),
            2 => format!(r#"{{"os":"windows","webglVendor":"{id}\u0000"}}"#),
            3 => format!(
                r#"{{"os":"windows","webglRenderer":"{id}{}"}}"#,
                "x".repeat(241)
            ),
            4 => format!(r#"{{"os":"linux","seed":{}}}"#, (1u64 << 53) + i),
            5 => format!(r#"{{"os":"linux","seed":-{},"webglVendor":"{id}"}}"#, i + 1),
            6 => format!(r#"{{"os":"macos","seed":{i},"os":"windows"}}"#),
            7 => format!(r#"{{"os":"linux","seed":{i},"deviceMemory":1e99}}"#),
            8 => format!(r#"{{"os":"ios","seed":{i},"devicePixelRatio":1e9999}}"#),
            9 => format!(
                r#"{{"os":"android","seed":{i},"fonts":[{}"x"]}}"#,
                r#""a","#.repeat(64 + rng.index(50))
            ),
            10 => format!(
                r#"{{"os":"linux","seed":{i},"portScanAllowlist":[{}1]}}"#,
                "1,".repeat(32 + rng.index(16))
            ),
            11 => format!(r#"{{"os":"windows","__proto__":{{"field":"{id}"}}}}"#),
            12 => format!(r#"{{"format":"{id}","fingerprint":{{"os":"windows"}}}}"#),
            13 => format!(r#"{{"fingerprint":{{"os":"windows","seed":{i}"#),
            14 => format!(r#"{{"os":"windows","seed":{i},"webglVendor":[]}}"#),
            _ => format!(r#"{{"os":"windows","seed":{i},"languages":[null]}}"#),
        };
        assert!(preset::parse(&raw, &fp).is_err(), "preset {i}");
        assert!(fixtures.insert(raw));
    }
    assert!(preset::parse(&" ".repeat(65537), &fp).is_err());
    println!("LUMA_FUZZ imports {}", fixtures.len());
}
