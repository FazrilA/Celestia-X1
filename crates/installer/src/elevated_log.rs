//! A private, authenticated log channel for the UAC child process.

use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::time::{Duration, Instant};
use windows::core::{w, HRESULT, PCWSTR};
use windows::Win32::Foundation::{LocalFree, BOOL, HANDLE, HLOCAL, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Com::CoCreateGuid;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PeekNamedPipe, PIPE_NOWAIT,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, GetProcessId, WaitForSingleObject};

pub(super) const PREFIX: &str = r"\\.\pipe\CelestiaX1SetupLog-";
const MAX_RECORD: usize = 64 * 1024;

pub(super) struct ElevatedLog {
    pipe: File,
    name: String,
    connected: bool,
    pending: Vec<u8>,
    overflow: bool,
}

impl ElevatedLog {
    pub(super) fn new() -> Result<Self> {
        let name = format!("{PREFIX}{:?}", unsafe { CoCreateGuid()? });
        let wide = crate::to_wide(&name);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: BOOL(0),
            };
            let handle = CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                1024,
                MAX_RECORD as u32,
                0,
                Some(&attributes),
            );
            let error = windows::core::Error::from_win32();
            let _ = LocalFree(HLOCAL(descriptor.0));
            if handle.is_invalid() {
                return Err(error).context("Could not create the helper log channel");
            }
            Ok(Self {
                pipe: File::from_raw_handle(handle.0),
                name,
                connected: false,
                pending: Vec::new(),
                overflow: false,
            })
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    fn consume(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' {
                if self.overflow {
                    crate::operation_log(format_args!(
                        "[Helper] A log message was too large and was omitted."
                    ));
                } else {
                    match serde_json::from_slice::<String>(&self.pending) {
                        Ok(message) => crate::operation_log(format_args!("[Helper] {message}")),
                        Err(_) => crate::operation_log(format_args!(
                            "[Helper] An invalid log message was omitted."
                        )),
                    }
                }
                self.pending.clear();
                self.overflow = false;
            } else if self.pending.len() < MAX_RECORD {
                self.pending.push(byte);
            } else {
                self.overflow = true;
            }
        }
    }

    fn drain(&mut self, expected_pid: u32) -> Result<()> {
        let handle = HANDLE(self.pipe.as_raw_handle());
        if !self.connected {
            match unsafe { ConnectNamedPipe(handle, None) } {
                Ok(()) => {}
                Err(error) if error.code() == HRESULT::from_win32(535) => {}
                Err(error) if error.code() == HRESULT::from_win32(536) => return Ok(()),
                Err(error) => {
                    return Err(error).context("Could not connect the helper log channel")
                }
            }
            let mut client_pid = 0;
            unsafe {
                GetNamedPipeClientProcessId(handle, &mut client_pid)?;
            }
            if client_pid != expected_pid {
                bail!("Unexpected process connected to the helper log channel");
            }
            self.connected = true;
            self.pipe.write_all(&[1])?;
        }
        // Bound each poll so log output cannot prevent process timeout handling.
        for _ in 0..16 {
            let mut available = 0;
            match unsafe { PeekNamedPipe(handle, None, 0, None, Some(&mut available), None) } {
                Ok(()) => {}
                Err(error) if error.code() == HRESULT::from_win32(109) => return Ok(()),
                Err(error) => return Err(error).context("Could not read the helper log channel"),
            }
            if available == 0 {
                break;
            }
            let mut buffer = [0u8; 8192];
            let length = (available as usize).min(buffer.len());
            let read = self.pipe.read(&mut buffer[..length])?;
            if read == 0 {
                break;
            }
            self.consume(&buffer[..read]);
        }
        Ok(())
    }

    pub(super) fn wait(&mut self, process: HANDLE, timeout_ms: u32) -> Result<u32> {
        let pid = unsafe { GetProcessId(process) };
        if pid == 0 {
            return Err(windows::core::Error::from_win32())
                .context("Missing helper process identity");
        }
        let start = Instant::now();
        loop {
            self.drain(pid)?;
            match unsafe { WaitForSingleObject(process, 20) } {
                WAIT_OBJECT_0 => {
                    self.drain(pid)?;
                    if !self.pending.is_empty() || self.overflow {
                        crate::operation_log(format_args!(
                            "[Helper] The final log message was incomplete."
                        ));
                    }
                    let mut code = 0;
                    unsafe {
                        GetExitCodeProcess(process, &mut code)?;
                    }
                    return Ok(code);
                }
                WAIT_TIMEOUT if start.elapsed() < Duration::from_millis(u64::from(timeout_ms)) => {}
                WAIT_TIMEOUT => bail!(
                    "The elevated helper did not finish within {} seconds",
                    timeout_ms / 1000
                ),
                _ => {
                    return Err(windows::core::Error::from_win32())
                        .context("Could not wait for the elevated helper")
                }
            }
        }
    }

    pub(super) fn wait_for_operation(self, process: HANDLE) -> Result<u32> {
        let pid = unsafe { GetProcessId(process) };
        if pid == 0 {
            return Err(windows::core::Error::from_win32())
                .context("Missing installer process identity");
        }
        let mut log = Some(self);
        let mut log_error = None;
        let mut warning = Instant::now();
        loop {
            if let Some(channel) = &mut log {
                if let Err(error) = channel.drain(pid) {
                    log_error = Some(error);
                    // Closing the channel unblocks writes while the transaction finishes safely.
                    log = None;
                }
            }
            match unsafe { WaitForSingleObject(process, 20) } {
                WAIT_OBJECT_0 => {
                    if let Some(channel) = &mut log {
                        channel.drain(pid)?;
                    }
                    if let Some(error) = log_error {
                        return Err(error).context("The protected operation exited, but its log channel failed. Review the target before retrying");
                    }
                    let mut code = 0;
                    unsafe { GetExitCodeProcess(process, &mut code)? };
                    return Ok(code);
                }
                WAIT_TIMEOUT => {
                    if warning.elapsed() >= Duration::from_secs(30) {
                        crate::operation_log(format_args!("Waiting for the protected operation to exit. It has not reported completion."));
                        warning = Instant::now();
                    }
                }
                _ => return Err(windows::core::Error::from_win32()).context("Could not observe the protected operation. Its completion could not be confirmed"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_pipe_fixture() {
        if let Ok(name) = std::env::var("CELESTIA_HELPER_LOG_TEST_PIPE") {
            let transaction = std::env::var_os("CELESTIA_HELPER_LOG_TEST_TRANSACTION").is_some();
            let connected = if transaction {
                crate::operation_log::connect_transaction_pipe(
                    &name,
                    std::env::var("CELESTIA_HELPER_LOG_TEST_OWNER")
                        .unwrap()
                        .parse()
                        .unwrap(),
                )
            } else {
                crate::operation_log::connect_elevated_pipe(&name)
            };
            if let Err(error) = connected {
                if std::env::var_os("CELESTIA_HELPER_LOG_TEST_REJECT").is_some() {
                    if let Ok(expected) = std::env::var("CELESTIA_HELPER_LOG_TEST_ERROR") {
                        assert!(error.to_string().contains(&expected), "{error:#}");
                    }
                    return;
                }
                panic!("{error:#}");
            }
            assert!(
                std::env::var_os("CELESTIA_HELPER_LOG_TEST_REJECT").is_none(),
                "The helper accepted an invalid channel"
            );
            crate::operation_log(format_args!("Registering the helper"));
            crate::operation_log(format_args!("Helper failure\nWindows error details"));
            if std::env::var_os("CELESTIA_HELPER_LOG_TEST_KEEPALIVE").is_some() {
                std::thread::sleep(if transaction {
                    Duration::from_millis(400)
                } else {
                    Duration::from_secs(10)
                });
            }
        }
    }

    #[test]
    fn helper_log_pipe_authenticates_the_child_and_captures_messages() {
        let mut log = ElevatedLog::new().unwrap();
        log.drain(std::process::id()).unwrap();
        let mut child = crate::hidden_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "elevated_log::tests::helper_pipe_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_HELPER_LOG_TEST_PIPE", log.name())
            .spawn()
            .unwrap();
        let (sender, events) = std::sync::mpsc::channel();
        let code =
            crate::with_operation_log(sender, || log.wait(HANDLE(child.as_raw_handle()), 5000))
                .unwrap();
        assert_eq!(code, 0);
        child.wait().unwrap();
        let messages = events
            .try_iter()
            .map(|event| event.message)
            .collect::<Vec<_>>();
        assert_eq!(
            messages,
            [
                "[Helper] Registering the helper",
                "[Helper] Helper failure\nWindows error details"
            ]
        );
    }

    #[test]
    fn helper_log_pipe_rejects_an_unexpected_process() {
        let mut log = ElevatedLog::new().unwrap();
        let mut child = crate::hidden_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "elevated_log::tests::helper_pipe_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_HELPER_LOG_TEST_PIPE", log.name())
            .env("CELESTIA_HELPER_LOG_TEST_REJECT", "1")
            .spawn()
            .unwrap();
        let start = Instant::now();
        let result = loop {
            match log.drain(child.id() + 1) {
                Err(error) => break Err(error),
                Ok(()) if start.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Ok(()) => break Ok(()),
            }
        };
        drop(log);
        child.wait().unwrap();
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Unexpected process"));
    }

    #[test]
    fn elevated_child_stops_when_the_controlling_installer_closes_the_pipe() {
        let mut log = ElevatedLog::new().unwrap();
        let mut child = crate::hidden_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "elevated_log::tests::helper_pipe_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_HELPER_LOG_TEST_PIPE", log.name())
            .env("CELESTIA_HELPER_LOG_TEST_KEEPALIVE", "1")
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !log.connected && start.elapsed() < Duration::from_secs(5) {
            log.drain(child.id()).unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(log.connected);
        drop(log);
        let wait = unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 3000) };
        if wait != WAIT_OBJECT_0 {
            let _ = child.kill();
            panic!("The helper continued after its controlling installer exited");
        }
        assert_eq!(child.wait().unwrap().code(), Some(1));
    }

    #[test]
    fn transaction_finishes_after_the_controlling_installer_closes_the_pipe() {
        let mut log = ElevatedLog::new().unwrap();
        let mut child = crate::hidden_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "elevated_log::tests::helper_pipe_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_HELPER_LOG_TEST_PIPE", log.name())
            .env("CELESTIA_HELPER_LOG_TEST_TRANSACTION", "1")
            .env(
                "CELESTIA_HELPER_LOG_TEST_OWNER",
                std::process::id().to_string(),
            )
            .env("CELESTIA_HELPER_LOG_TEST_KEEPALIVE", "1")
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !log.connected && start.elapsed() < Duration::from_secs(5) {
            log.drain(child.id()).unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(log.connected);
        drop(log);
        assert_eq!(
            unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 3000) },
            WAIT_OBJECT_0
        );
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn transaction_wait_drains_messages_until_the_operation_exits() {
        let log = ElevatedLog::new().unwrap();
        let mut child = crate::hidden_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "elevated_log::tests::helper_pipe_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_HELPER_LOG_TEST_PIPE", log.name())
            .env("CELESTIA_HELPER_LOG_TEST_TRANSACTION", "1")
            .env(
                "CELESTIA_HELPER_LOG_TEST_OWNER",
                std::process::id().to_string(),
            )
            .env("CELESTIA_HELPER_LOG_TEST_KEEPALIVE", "1")
            .spawn()
            .unwrap();
        let (sender, events) = std::sync::mpsc::channel();
        let code = crate::with_operation_log(sender, || {
            log.wait_for_operation(HANDLE(child.as_raw_handle()))
        })
        .unwrap();
        assert_eq!(code, 0);
        assert!(child.wait().unwrap().success());
        assert_eq!(events.try_iter().count(), 2);
    }

    #[test]
    fn transaction_pipe_rejects_a_different_declared_owner() {
        let log = ElevatedLog::new().unwrap();
        let mut child = crate::hidden_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "elevated_log::tests::helper_pipe_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_HELPER_LOG_TEST_PIPE", log.name())
            .env("CELESTIA_HELPER_LOG_TEST_TRANSACTION", "1")
            .env(
                "CELESTIA_HELPER_LOG_TEST_OWNER",
                (std::process::id() + 1).to_string(),
            )
            .env("CELESTIA_HELPER_LOG_TEST_REJECT", "1")
            .env("CELESTIA_HELPER_LOG_TEST_ERROR", "different installer")
            .spawn()
            .unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 3000) },
            WAIT_OBJECT_0
        );
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn malformed_and_oversized_helper_records_are_bounded() {
        let mut log = ElevatedLog::new().unwrap();
        let (sender, events) = std::sync::mpsc::channel();
        crate::with_operation_log(sender, || {
            log.consume(b"\"helper failed\\nwith details\"\n");
            log.consume(b"invalid\n");
            log.consume(&vec![b'x'; MAX_RECORD + 100]);
            assert!(log.pending.len() <= MAX_RECORD);
            log.consume(b"\n\"rollback complete\"\n");
        });
        let messages = events
            .try_iter()
            .map(|event| event.message)
            .collect::<Vec<_>>();
        assert_eq!(messages.len(), 4);
        assert!(messages[0].contains("helper failed\nwith details"));
        assert!(messages[1].contains("invalid log"));
        assert!(messages[2].contains("too large"));
        assert!(messages[3].contains("rollback complete"));
    }
}
