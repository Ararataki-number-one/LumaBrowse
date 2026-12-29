#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn has_command(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn find_windres() -> Option<PathBuf> {
    let names = ["windres.exe", "x86_64-w64-mingw32-windres.exe"];
    if let Some(custom_bin) = env::var_os("LUMA_MINGW_BIN") {
        let dir = PathBuf::from(custom_bin);
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    for dir in [r"C:\msys64\mingw64\bin", r"C:\mingw64\bin"] {
        for name in names {
            let candidate = Path::new(dir).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn setup_windres_shim() {
    if cfg!(not(target_os = "windows")) || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu")
    {
        return;
    }
    if has_command("gcc") {
        return;
    }
    let Some(windres) = find_windres() else {
        return;
    };
    let Ok(out_dir) = env::var("OUT_DIR") else {
        return;
    };
    let shim_dir = Path::new(&out_dir).join("rc-shim");
    if fs::create_dir_all(&shim_dir).is_err() {
        return;
    }
    // Pure Windows batch passthrough preprocessor for GNU windres when no C compiler is installed.
    // GNU windres calls `gcc -E -xc-header -DRC_INVOKED <file>` (or pipes stdin when no file arg).
    let gcc_shim = shim_dir.join("gcc.cmd");
    let script = "@echo off\r\nsetlocal enabledelayedexpansion\r\nset \"last=\"\r\nfor %%A in (%*) do set \"last=%%~A\"\r\nif defined last if exist \"!last!\" (\r\n  type \"!last!\"\r\n  exit /b 0\r\n)\r\nmore\r\nexit /b 0\r\n";
    if fs::write(&gcc_shim, script).is_err() {
        return;
    }
    let mut paths: Vec<PathBuf> = vec![shim_dir];
    if let Some(parent) = windres.parent() {
        paths.push(parent.to_path_buf());
    }
    if let Some(existing) = env::var_os("PATH") {
        paths.extend(env::split_paths(&existing));
    }
    if let Ok(joined) = env::join_paths(paths) {
        // SAFETY: build script is single-threaded prior to invoking tauri_build::build().
        unsafe { env::set_var("PATH", joined) };
    }
}

fn main() {
    setup_windres_shim();
    tauri_build::build();
    // Cargo's link-arg-tests covers integration tests. The lib unit-test harness
    // links this same Common Controls v6 resource via its test-only link attribute.
    if cfg!(target_os = "windows")
        && let Ok(out_dir) = env::var("OUT_DIR")
    {
        let res_lib = Path::new(&out_dir).join("libresource.a");
        if res_lib.is_file() {
            println!("cargo:rustc-link-search=native={out_dir}");
            println!("cargo:rustc-link-arg-tests={}", res_lib.display());
            println!("cargo:rustc-link-arg-examples={}", res_lib.display());
        }
    }
}
