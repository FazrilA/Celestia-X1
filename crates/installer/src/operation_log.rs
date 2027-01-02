use anyhow::{bail, Context, Result};
use std::cell::RefCell;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};
use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe};

#[derive(Debug)]
pub(crate) struct OperationEvent {
    pub message: String,
}

thread_local! {
    static EVENTS: RefCell<Option<Sender<OperationEvent>>> = const { RefCell::new(None) };
    static ELEVATED_PIPE: RefCell<Option<File>> = const { RefCell::new(None) };
}

pub(crate) fn has_elevated_pipe() -> bool {
    ELEVATED_PIPE.with(|pipe| pipe.borrow().is_some())
}

pub(crate) fn connect_elevated_pipe(name: &str) -> Result<()> {
    connect_pipe(name, None)
}

pub(crate) fn connect_transaction_pipe(name: &str, owner_pid: u32) -> Result<()> {
    connect_pipe(name, Some(owner_pid))
}

fn connect_pipe(name: &str, owner_pid: Option<u32>) -> Result<()> {
    let suffix = name
        .strip_prefix(crate::elevated_log::PREFIX)
        .context("Invalid helper log pipe")?;
    if suffix.len() > 64
        || suffix.is_empty()
        || !suffix
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '-' | '{' | '}'))
    {
        bail!("Invalid helper log pipe name");
    }
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags((SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).0)
        .open(name)
        .context("Could not connect to the installer log channel")?;
    if let Some(expected) = owner_pid {
        let mut actual = 0;
        unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut actual)? };
        if actual != expected {
            bail!("The protected operation log belongs to a different installer. No installation changes were made.");
        }
    }
    let start = Instant::now();
    loop {
        let mut available = 0;
        unsafe {
            PeekNamedPipe(
                HANDLE(pipe.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )?;
        }
        if available > 0 {
            break;
        }
        if start.elapsed() >= Duration::from_secs(30) {
            bail!("Installer log handshake timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut ack = [0];
    pipe.read_exact(&mut ack)?;
    if ack != [1] {
        bail!("Installer log handshake was invalid");
    }
    let owner_watch = owner_pid.is_none().then(|| pipe.try_clone()).transpose()?;
    ELEVATED_PIPE.with(|sink| *sink.borrow_mut() = Some(pipe));
    let Some(owner_watch) = owner_watch else {
        return Ok(());
    };
    std::thread::Builder::new()
        .name("installer-log-owner".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_millis(100));
            if unsafe {
                PeekNamedPipe(
                    HANDLE(owner_watch.as_raw_handle()),
                    None,
                    0,
                    None,
                    None,
                    None,
                )
            }
            .is_err()
            {
                // An elevated operation must not continue after its controlling installer disappears.
                std::process::exit(1);
            }
        })
        .context("Could not monitor the controlling installer")?;
    Ok(())
}

pub(crate) fn with_operation_log<T>(sender: Sender<OperationEvent>, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Sender<OperationEvent>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            EVENTS.with(|events| *events.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(EVENTS.with(|events| events.replace(Some(sender))));
    run()
}

pub(crate) fn operation_log(message: fmt::Arguments<'_>) {
    let message = message.to_string();
    let sent = EVENTS.with(|events| {
        if let Some(sender) = events.borrow().as_ref() {
            let _ = sender.send(OperationEvent {
                message: message.clone(),
            });
            true
        } else {
            false
        }
    });
    let elevated = ELEVATED_PIPE.with(|sink| {
        let mut sink = sink.borrow_mut();
        let Some(pipe) = sink.as_mut() else {
            return false;
        };
        let mut bounded = message.clone();
        if bounded.len() > 8192 {
            let mut end = 8192;
            while !bounded.is_char_boundary(end) {
                end -= 1;
            }
            bounded.truncate(end);
            bounded.push_str(" [message truncated]");
        }
        if let Ok(mut record) = serde_json::to_vec(&bounded) {
            record.push(b'\n');
            let _ = pipe.write_all(&record);
        }
        true
    });
    if !sent && !elevated {
        let _ = writeln!(std::io::stdout(), "{message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_log_client_rejects_files_and_remote_pipe_names() {
        for invalid in [
            r"C:\Temp\log.txt",
            r"\\server\pipe\CelestiaX1SetupLog-123",
            "",
            r"\\.\pipe\CelestiaX1SetupLog-../../file",
        ] {
            assert!(connect_elevated_pipe(invalid).is_err());
        }
    }

    #[test]
    fn log_is_scoped_to_worker_and_restored_after_panic() {
        let (outer, outer_events) = std::sync::mpsc::channel();
        let (inner, inner_events) = std::sync::mpsc::channel();
        with_operation_log(outer, || {
            operation_log(format_args!("first"));
            let _ = std::panic::catch_unwind(|| {
                with_operation_log(inner, || {
                    operation_log(format_args!("helper failed"));
                    panic!("test worker failure");
                })
            });
            operation_log(format_args!("rollback"));
        });
        assert_eq!(
            inner_events
                .try_iter()
                .map(|e| e.message)
                .collect::<Vec<_>>(),
            ["helper failed"]
        );
        assert_eq!(
            outer_events
                .try_iter()
                .map(|e| e.message)
                .collect::<Vec<_>>(),
            ["first", "rollback"]
        );
        EVENTS.with(|events| assert!(events.borrow().is_none()));
    }
}
