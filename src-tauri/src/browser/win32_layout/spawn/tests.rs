use super::{Mode, pipe_handles, spawn};
use crate::core::Result;
use std::{
    io::Write,
    os::windows::{
        io::{AsHandle, AsRawHandle},
        process::CommandExt,
    },
    process::Command,
};
use windows::Win32::{
    Foundation::{GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT},
    System::Threading::{CREATE_NO_WINDOW, STARTUPINFOW},
};

fn inheritable(pipe: &impl AsRawHandle) -> Result<bool> {
    let mut flags = 0;
    // SAFETY: The borrowed pipe is live and flags points to a writable DWORD.
    unsafe {
        GetHandleInformation(HANDLE(pipe.as_raw_handle()), &mut flags)?;
    }
    Ok(flags & HANDLE_FLAG_INHERIT.0 != 0)
}

#[test]
fn invalid_command_lines_fail_before_process_creation() {
    let path = std::path::Path::new("not-an-executable");
    for (args, environment) in [
        (vec!["a\0b".into()], Vec::new()),
        (vec![], vec![("KEY".into(), "data\0extra".into())]),
        (vec![], vec![("BAD=KEY".into(), "test".into())]),
        (vec!["x".repeat(32_767)], Vec::new()),
    ] {
        let Err(error) = spawn(path, &args, false, &environment, Mode::Headless, None) else {
            panic!("invalid input accepted");
        };
        let message = error.to_string();
        assert!(message.contains("无效字符") || message.contains("过长"));
    }
}

#[test]
fn failed_pipe_spawn_restores_both_inheritance_flags() -> Result<()> {
    let (read, write) = std::io::pipe()?;
    let result: Result<()> = pipe_handles::with_pair(
        [read.as_handle(), write.as_handle()],
        STARTUPINFOW::default(),
        |_| {
            assert!(inheritable(&read)? && inheritable(&write)?);
            Err("injected launch failure".into())
        },
    );
    assert!(result.is_err());
    assert!(!inheritable(&read)? && !inheritable(&write)?);
    Ok(())
}

#[test]
fn hidden_child_inherits_only_the_requested_pair() -> Result<()> {
    // The owner runs in its own hidden process. Other concurrent tests cannot
    // inherit the deliberately marked decoy handles during this experiment.
    const ROLE: &str = "LUMA_UNIT_PIPE_ROLE";
    let exe = std::env::current_exe()?;
    let args = [
        "--exact",
        "browser::win32_layout::spawn::tests::hidden_child_inherits_only_the_requested_pair",
        "--test-threads=1",
    ];
    match std::env::var(ROLE).as_deref() {
        Ok("receiver") => {
            std::thread::sleep(std::time::Duration::from_millis(1200));
            return Ok(());
        }
        Ok("owner") => {}
        _ => {
            let test = Command::new(exe)
                .args(args)
                .env(ROLE, "owner")
                .creation_flags(CREATE_NO_WINDOW.0)
                .output()?;
            assert!(
                test.status.success(),
                "{}",
                String::from_utf8_lossy(&test.stdout)
            );
            assert!(String::from_utf8_lossy(&test.stdout).contains("1 passed"));
            return Ok(());
        }
    }
    let (first, mut first_send) = std::io::pipe()?;
    let (second, mut second_send) = std::io::pipe()?;
    let (other, mut other_send) = std::io::pipe()?;
    let (unused, _unused_send) = std::io::pipe()?;
    let mut child = pipe_handles::with_pair(
        [other.as_handle(), unused.as_handle()],
        STARTUPINFOW::default(),
        |_| {
            assert!(inheritable(&other)?);
            spawn(
                &exe,
                &args.map(String::from),
                true,
                &[(ROLE.into(), "receiver".into())],
                Mode::Headless,
                Some([first.as_handle(), second.as_handle()]),
            )
        },
    )?;
    drop((first, second, other, unused));
    let included = first_send.write_all(b"1").is_ok() && second_send.write_all(b"2").is_ok();
    let excluded = other_send.write_all(b"3").is_err();
    child.wait()?;
    assert_eq!(child.try_wait()?, Some(0));
    assert!(included && excluded);
    Ok(())
}
