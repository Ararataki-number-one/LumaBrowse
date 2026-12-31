use super::candidates::is_fingerprint_chromium_path;
use super::types::{LaunchMode, LaunchSpec};
use crate::browser::win32_layout;
use crate::core::model::Profile;
use crate::core::vault::Result;

fn format_accept_lang(langs: &[String]) -> String {
    // adryfish/fingerprint-chromium parses `--accept-lang` directly into `navigator.languages`
    // and builds HTTP `Accept-Language` q-weights automatically, so pass clean comma-separated tags.
    langs
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",")
}

fn fp_platform_version(os: &str, os_version: &str) -> String {
    match os {
        "windows" => match os_version.trim() {
            "11" => "15.0.0".into(),
            "10" | "" => "10.0.19045".into(),
            other if other.contains('.') => other.to_owned(),
            other => format!("{other}.0.0"),
        },
        "macos" => {
            let v = os_version.trim();
            if v.is_empty() {
                "15.2.0".into()
            } else if v.matches('.').count() >= 2 {
                v.to_owned()
            } else {
                format!("{v}.0")
            }
        }
        "linux" => "6.8.0".into(),
        _ => "15.0.0".into(),
    }
}

pub fn build_chromium_flags(profile: &Profile, spec: &LaunchSpec) -> Result<Vec<String>> {
    let config = &profile.config;
    let fp = &config.fingerprint;
    let is_fp = spec.is_fingerprint_patched
        || is_fingerprint_chromium_path(&spec.executable, &config.runtime_version);
    let mut args = vec![
        format!("--user-data-dir={}", spec.directory()?),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-sync".into(),
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--disable-domain-reliability".into(),
        "--disable-breakpad".into(),
        "--disable-client-side-phishing-detection".into(),
        "--metrics-recording-only".into(),
        "--no-pings".into(),
        format!("--window-size={},{}", config.width, config.height),
    ];
    // Strip zero-fingerprint-impact Chrome background daemons (spare renderer, ML optimization
    // downloads, Cast/MediaRouter, Translate) so every window is BOTH faster and lighter (-60~100 MB).
    // Never pass `--optimize-for-size` or `--disable-gpu-shader-disk-cache`: they cause V8 GC
    // stop-the-world pauses and CPU shader recompilation hitches on modern web apps.
    let perf = match spec.performance_mode.as_str() {
        "balanced" => "balanced",
        "ultra" => "ultra",
        _ => "eco",
    };
    let mut disable_features = vec![
        "SpareRendererForSitePerProcess",
        "OptimizationHints",
        "OptimizationGuideModelDownloading",
        "MediaRouter",
        "DialMediaRouteProvider",
        "InterestFeedContentSuggestions",
        "Translate",
        "PreloadMediaEngagementData",
    ];
    if perf != "balanced" {
        disable_features.push("SkiaGraphite");
        disable_features.push("Vulkan");
        disable_features.push("UseVulkan");
        args.push("--enable-features=HighEfficiencyModeAvailable,MemoryPurgeInBackground".into());
    }
    if perf == "ultra" {
        disable_features.push("BackForwardCache");
        args.push("--disable-back-forward-cache".into());
    }
    if spec.launch_mode == LaunchMode::Headless && perf != "balanced" {
        // Skip speculative UI and model startup. Keep user extensions and site isolation.
        disable_features.extend(["Prewarm", "OptimizationGuideOnDeviceModel"]);
        args.push("--disable-default-apps".into());
        args.push("--disable-component-extensions-with-background-pages".into());
    }
    args.push(format!("--disable-features={}", disable_features.join(",")));
    let is_ultra_headless = spec.launch_mode == LaunchMode::Headless && perf == "ultra";
    match perf {
        "ultra" => {
            args.push("--renderer-process-limit=3".into());
            args.push("--process-per-site".into());
            args.push("--disk-cache-size=33554432".into());
            args.push("--media-cache-size=8388608".into());
        }
        "eco" => {
            // Keep full V8 TurboFan speed & generous renderer isolation so heavy AI/SaaS apps
            // stay 100% silky while Chrome's native Memory Saver reclaims idle background tabs.
            args.push("--disk-cache-size=134217728".into());
            args.push("--media-cache-size=33554432".into());
        }
        _ => {}
    }
    if is_ultra_headless {
        // Ultra Headless skips the GPU process completely for maximum multi-instance RAM savings.
        args.push("--disable-gpu".into());
        args.push("--disable-gpu-compositing".into());
        if !config.mute {
            args.push("--mute-audio".into());
        }
    } else if !(fp.enabled && !fp.hardware_acceleration) {
        // Native ANGLE D3D11 with disk shader cache enabled = butter-smooth 60/120Hz scrolling.
        // Leave adapter selection to Windows to avoid forcing a cross-GPU copy on hybrid displays.
        if perf != "balanced" {
            args.push("--use-angle=d3d11".into());
        }
        args.push("--enable-gpu-rasterization".into());
        if spec.launch_mode == LaunchMode::Headless && !config.mute {
            args.push("--mute-audio".into());
        }
    }
    // Fingerprint-Chromium natively suppresses webdriver without triggering the unsupported-flag infobar;
    // keep the flag only for standard system Chrome/Edge fallback engines.
    if !is_fp {
        args.push("--disable-blink-features=AutomationControlled".into());
    }
    if fp.language_mode != "system"
        && let Some(language) = fp.languages.first()
    {
        args.push(format!("--lang={language}"));
        if is_fp {
            let accept = format_accept_lang(&fp.languages);
            if !accept.is_empty() {
                args.push(format!("--accept-lang={accept}"));
            }
        }
    }
    // On Fingerprint-Chromium with auto UA, let C++ --fingerprint-brand/platform synthesize 100% native UA + Client Hints + GREASE
    if fp.enabled && (!is_fp || fp.user_agent_mode == "custom") && !fp.user_agent.is_empty() {
        args.push(format!("--user-agent={}", fp.effective_user_agent()));
    }
    if fp.enabled && !fp.hardware_acceleration {
        args.push("--disable-gpu".into());
    }
    if fp.enabled && matches!(fp.webrtc.as_str(), "disabled" | "proxy_only" | "replace") {
        args.push("--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into());
        args.push("--enforce-webrtc-ip-permission-check".into());
        if is_fp {
            args.push("--disable-non-proxied-udp".into());
        }
    }
    if fp.enabled && is_fp {
        let seed32 = ((fp.seed ^ (fp.seed >> 32)) as u32).max(1);
        let plat = match fp.os.as_str() {
            "macos" => "macos",
            "linux" => "linux",
            _ => "windows",
        };
        let plat_ver = fp_platform_version(plat, &fp.os_version);
        let brand_ver = if fp.user_agent_mode == "auto" && !spec.engine_version.trim().is_empty() {
            spec.engine_version.trim().to_owned()
        } else if !fp.browser_version.trim().is_empty() {
            format!("{}.0.0.0", fp.browser_version.trim())
        } else {
            String::new()
        };
        args.push(format!("--fingerprint={seed32}"));
        args.push(format!("--fingerprint-platform={plat}"));
        args.push(format!("--fingerprint-platform-version={plat_ver}"));
        args.push("--fingerprint-brand=Chrome".into());
        if !brand_ver.is_empty() {
            args.push(format!("--fingerprint-brand-version={brand_ver}"));
        }
        if fp.cpu_cores > 0 {
            args.push(format!(
                "--fingerprint-hardware-concurrency={}",
                fp.cpu_cores
            ));
        }
        if fp.timezone_mode != "system" && !fp.timezone.is_empty() {
            args.push(format!("--timezone={}", fp.timezone));
        }
        // Adryfish Chrome 144+ granular --disable-spoofing=<font,audio,canvas,clientrects,gpu>
        let mut disabled_spoofs = Vec::new();
        if fp.fonts_mode == "real" {
            disabled_spoofs.push("font");
        }
        if fp.audio == "real" {
            disabled_spoofs.push("audio");
        }
        if fp.canvas == "real" || spec.engine_version.trim() == "150.0.7871.186" {
            // 150.0.7871.186 has an upstream canvas readback crash regression; guard it automatically.
            disabled_spoofs.push("canvas");
        }
        if fp.client_rects == "real" {
            disabled_spoofs.push("clientrects");
        }
        if fp.webgl_image == "real" && fp.webgl_metadata == "real" {
            disabled_spoofs.push("gpu");
        }
        if !disabled_spoofs.is_empty() {
            args.push(format!("--disable-spoofing={}", disabled_spoofs.join(",")));
        }
    }
    if spec.dark {
        args.push("--force-dark-mode".into());
    }
    if config.mute {
        args.push("--mute-audio".into());
    }
    if let Some(port) = spec.bridge_port()? {
        args.push(format!("--proxy-server=http://127.0.0.1:{port}"));
        args.push("--proxy-bypass-list=<-loopback>".into());
    }
    if let Some(port) = spec.cdp_port {
        args.push(format!("--remote-debugging-port={port}"));
    }
    match spec.launch_mode {
        LaunchMode::Headless => {
            args.push("--headless=new".into());
            args.push("--disable-backgrounding-occluded-windows".into());
            args.push("--disable-renderer-backgrounding".into());
        }
        LaunchMode::Stealth => {
            args.push("--disable-backgrounding-occluded-windows".into());
            args.push("--disable-renderer-backgrounding".into());
            if spec.background {
                args.push("--window-position=0,0".into());
            } else {
                args.push(format!(
                    "--window-position={},{}",
                    win32_layout::OFFSCREEN,
                    win32_layout::OFFSCREEN
                ));
            }
        }
        LaunchMode::Visible => {
            if spec.background {
                // Real headed pipeline on dedicated hidden Win32 desktop (`WinSta0\LumaBrowseBg`) — no --headless=new!
                args.push("--window-position=0,0".into());
            }
        }
    }
    Ok(args)
}
