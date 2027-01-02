use super::{build_format_options_from_json, install::replace_engine, parse_yt_dlp_progress_line};
use serde_json::json;
use std::{fs, sync::atomic::AtomicBool};

#[test]
fn engine_cancel_and_failed_replace_preserve_old() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&root).unwrap();
    let dest = root.join("engine");
    fs::write(&dest, b"old").unwrap();
    for cancel in [true, false] {
        assert!(replace_engine(&root.join("missing"), &dest, &AtomicBool::new(cancel)).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"old");
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn parses_yt_dlp_progress_template_and_format_options() {
    let sample =
        parse_yt_dlp_progress_line("LUMA_PROG| 42.5%|10485760|24672376|NA| 5.20MiB/s|00:03")
            .expect("should parse progress line");
    assert!((sample.percent.unwrap() - 42.5).abs() < 0.01);
    assert_eq!(sample.downloaded_bytes, Some(10_485_760));
    assert_eq!(sample.total_bytes, Some(24_672_376));
    assert_eq!(sample.speed_text, "5.20MiB/s");
    assert_eq!(sample.eta_text, "00:03");

    let meta = json!({
        "title": "Sample 4K Video",
        "formats": [
            { "height": 2160, "vcodec": "vp9", "acodec": "none", "filesize": 120000000 },
            { "height": 1080, "vcodec": "avc1", "acodec": "none", "filesize": 45000000 },
            { "height": 720, "vcodec": "avc1", "acodec": "none", "filesize": 20000000 },
            { "height": null, "vcodec": "none", "acodec": "opus", "filesize": 4200000 }
        ]
    });
    let opts = build_format_options_from_json(&meta);
    assert_eq!(opts.len(), 5);
    assert_eq!(opts[0].id, "best");
    assert_eq!(opts[0].resolution, "4K / 2160p");
    assert_eq!(opts[0].filesize_bytes, Some(120_000_000));
    assert_eq!(opts[3].id, "audio_mp3");
    assert!(opts[3].audio_only);
    assert_eq!(opts[4].id, "best_sub");
    assert!(opts[4].with_subtitles);
}

#[test]
fn media_engine_share_text_and_format_fallbacks() {
    use super::discovery::format_spec;
    use super::extract_media_url;
    for (raw, expected) in [
        (
            "【标题】https://b23.tv/abc。）】 推荐看",
            "https://b23.tv/abc",
        ),
        (
            "4.82 复制打开抖音 https://v.douyin.com/xyz/",
            "https://v.douyin.com/xyz/",
        ),
        (
            "BV1abcdefghi",
            "https://www.bilibili.com/video/BV1abcdefghi/",
        ),
        (
            "推荐看 BV1xx411c7mD 这个教程",
            "https://www.bilibili.com/video/BV1xx411c7mD/",
        ),
        (
            "http://127.0.0.1 https://youtu.be/example?a=1&b=2!",
            "https://youtu.be/example?a=1&b=2",
        ),
    ] {
        assert_eq!(extract_media_url(raw).as_deref(), Some(expected));
    }
    for bad in [
        "javascript:alert(1)",
        "file:///d:/movie",
        "BV1",
        "https://user:pass@example.org",
        "http://192.168.1.1/",
        "http://[::1]/",
        "http://localhost/",
    ] {
        assert!(extract_media_url(bad).is_none());
    }
    for id in ["best", "best_sub", "audio_mp3", "720p", "1080p"] {
        assert!(!format_spec(id, false).contains('+'));
        assert_eq!(format_spec(id, true).contains('+'), id != "audio_mp3");
    }
}

#[test]
fn media_engine_uses_utf8_and_discovered_runtime() {
    let command = super::discovery::media_command(std::path::Path::new("yt-dlp.exe"));
    let cmd = command.as_std();
    let env: std::collections::HashMap<_, _> = cmd.get_envs().collect();
    for (key, value) in [("PYTHONUTF8", "1"), ("PYTHONIOENCODING", "utf-8")] {
        assert_eq!(
            env[std::ffi::OsStr::new(key)],
            Some(std::ffi::OsStr::new(value))
        );
    }
    let args: Vec<_> = cmd.get_args().collect();
    assert!(args.windows(2).any(|pair| pair == ["--encoding", "utf-8"]));
    for arg in ["--windows-filenames", "--no-color"] {
        assert!(args.contains(&std::ffi::OsStr::new(arg)));
    }
    if let Some(node) = super::locate_node() {
        assert!(args.windows(2).any(|pair| pair[0] == "--js-runtimes"
            && pair[1].to_string_lossy() == format!("node:{}", node.display())));
    }
}
