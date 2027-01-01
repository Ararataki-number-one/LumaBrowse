use super::*;

#[test]
fn parses_all_17_cloud_drives_extract_codes_direct_http_and_magnet() {
    let sample = r#"
链接：https://pan.baidu.com/s/1AbCdEfGhIjK 提取码：xy9z 复制这段内容
夸克资源 https://pan.quark.cn/s/9876543210ab?pwd=qwer
阿里云盘：https://www.alipan.com/s/aliyun123
访问码: 8899
123云盘：https://www.123865.com/s/demo-123 密码：2026
蓝奏云 https://wwx.lanzoul.com/iAbC123de 密码:abcd
UC网盘 https://drive.uc.cn/s/ucdemo123
115网盘 https://115.com/s/sw3demo?password=a1b2
天翼云盘 https://cloud.189.cn/t/ty123456（访问码：4567）
移动云盘 https://caiyun.139.com/m/i?123456 提取码: m139
迅雷云盘 https://pan.xunlei.com/s/VNdemo123 提取码：xl88
PikPak https://mypikpak.com/s/VOdemo123
TeraBox https://www.terabox.com/s/1TeraDemo888 提取码：tb66
腾讯微云 https://share.weiyun.com/WyDemo999 密码：wy77
城通网盘 https://url01.ctfile.com/f/12345-67890 密码：6666
奶牛快传 https://cowtransfer.com/s/demo9988 取件码: 7788
文叔叔 https://www.wenshushu.cn/f/demo123
Google Drive https://drive.google.com/file/d/1ABC/view
OneDrive https://1drv.ms/u/s!demo123
MEGA https://mega.nz/file/demo#key123
直链软件 https://releases.example.com/archive/LumaBrowse-v3.1.0.zip
磁力测试 magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567
"#;
    let parsed = parse_cloud_share_text(sample);
    let by_id: std::collections::HashMap<&str, &ParsedCloudLink> =
        parsed.iter().map(|p| (p.provider_id.as_str(), p)).collect();

    for expected in [
        "baidu",
        "quark",
        "aliyun",
        "pan123",
        "lanzou",
        "uc",
        "pan115",
        "tianyi",
        "caiyun",
        "xunlei",
        "pikpak",
        "terabox",
        "weiyun",
        "ctfile",
        "cowtransfer",
        "wenshushu",
        "gdrive",
        "onedrive",
        "mega",
        "direct_http",
        "magnet",
    ] {
        assert!(
            by_id.contains_key(expected),
            "Missing expected provider '{expected}' in parsed results: {parsed:?}"
        );
    }

    assert_eq!(by_id["baidu"].extract_code, "xy9z");
    assert_eq!(by_id["quark"].extract_code, "qwer");
    assert_eq!(by_id["aliyun"].extract_code, "8899");
    assert_eq!(by_id["pan123"].extract_code, "2026");
    assert_eq!(by_id["lanzou"].extract_code, "abcd");
    assert_eq!(by_id["tianyi"].extract_code, "4567");
    assert_eq!(by_id["caiyun"].extract_code, "m139");
    assert_eq!(by_id["xunlei"].extract_code, "xl88");
    assert_eq!(by_id["terabox"].extract_code, "tb66");
    assert_eq!(by_id["weiyun"].extract_code, "wy77");
    assert_eq!(by_id["ctfile"].extract_code, "6666");
    assert_eq!(by_id["cowtransfer"].extract_code, "7788");
    assert!(by_id["direct_http"].supports_direct_download);
    assert_eq!(by_id["magnet"].link_kind, "magnet");

    // Verify path traversal & reserved filename sanitization
    assert_eq!(sanitize_filename("../../evil.exe"), "evil.exe");
    assert_eq!(sanitize_filename(".."), "download.bin");
    assert!(sanitize_filename("CON").starts_with("file_"));
}
