//! Elevated file transactions keep the initiating user's profile and finish their rollback.

use anyhow::{bail, Context, Result};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows::Win32::Security::{
    GetLengthSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

fn inside_program_files(target: &Path, program_files: &Path) -> bool {
    let mut target = target.components();
    for expected in program_files.components() {
        if !target.next().is_some_and(|actual| {
            actual
                .as_os_str()
                .eq_ignore_ascii_case(expected.as_os_str())
        }) {
            return false;
        }
    }
    target.next().is_some()
}

pub(super) fn needs_elevation(target: &Path) -> Result<bool> {
    Ok(!crate::is_elevated()
        && inside_program_files(
            &crate::canonical_destination(target)?,
            &crate::canonical_destination(&crate::program_files_dir())?,
        ))
}

fn user_sid(process: HANDLE) -> Result<Vec<u8>> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let token = HANDLE(token.as_raw_handle());
        let mut length = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut length);
        let mut data = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
        GetTokenInformation(
            token,
            TokenUser,
            Some(data.as_mut_ptr().cast()),
            length,
            &mut length,
        )?;
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        Ok(std::slice::from_raw_parts(
            user.User.Sid.0.cast::<u8>(),
            GetLengthSid(user.User.Sid) as usize,
        )
        .to_vec())
    }
}

fn session(pid: u32) -> Result<u32> {
    let mut session = 0;
    unsafe { ProcessIdToSessionId(pid, &mut session)? };
    Ok(session)
}

fn image(process: HANDLE) -> Result<PathBuf> {
    let mut name = vec![0; 32768];
    let mut length = name.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut length,
        )?;
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&name[..length as usize])).canonicalize()?)
}

pub(super) fn validate_owner(pid: u32) -> Result<OwnedHandle> {
    let parent = unsafe {
        OwnedHandle::from_raw_handle(
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )?
            .0,
        )
    };
    let parent_handle = HANDLE(parent.as_raw_handle());
    let current = unsafe { GetCurrentProcess() };
    if unsafe { WaitForSingleObject(parent_handle, 0) } != WAIT_TIMEOUT {
        bail!(
            "The controlling installer is no longer available. No installation changes were made."
        );
    }
    if user_sid(parent_handle)? != user_sid(current)?
        || session(pid)? != session(std::process::id())?
    {
        bail!("Program Files installation requires administrator approval for the same Windows account. Different administrator credentials would change the installation owner. Cancel and choose a folder writable by your account, or use an administrator account directly. No installation changes were made.");
    }
    if !image(parent_handle)?
        .as_os_str()
        .eq_ignore_ascii_case(image(current)?.as_os_str())
    {
        bail!("The controlling process is not this installer. No installation changes were made.");
    }
    Ok(parent)
}

pub(super) fn run(args: &str) -> Result<()> {
    let exe = std::env::current_exe()?;
    let file = crate::shell_path_wide(&exe);
    let log = crate::elevated_log::ElevatedLog::new()?;
    let params = crate::to_wide(&format!(
        "{args} --operation-owner {} --log-pipe \"{}\"",
        std::process::id(),
        log.name()
    ));
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let launched = unsafe { ShellExecuteExW(&mut info) };
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    launched.context(
        "Administrator approval was cancelled or the protected installation could not start",
    )?;
    if info.hProcess.is_invalid() {
        bail!("The elevated installer process handle is missing. Installation completion could not be confirmed.");
    }
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    let code = log.wait_for_operation(HANDLE(process.as_raw_handle()))?;
    if code != 0 {
        bail!("Protected installation failed with exit code 0x{code:08X}. Review the Installation Log before retrying.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_directory_detection_uses_components_and_case_insensitive_paths() {
        let root = Path::new(r"C:\Program Files");
        assert!(inside_program_files(
            Path::new(r"c:\PROGRAM FILES\Celestia-X1"),
            root
        ));
        for path in [
            r"C:\Program Files",
            r"C:\Program Files old\Celestia-X1",
            r"E:\Apps\Celestia-X1",
        ] {
            assert!(!inside_program_files(Path::new(path), root));
        }
    }

    #[test]
    fn operation_owner_must_be_a_live_matching_installer() {
        assert!(validate_owner(std::process::id()).is_ok());
        assert!(validate_owner(u32::MAX).is_err());
        let mut child = crate::hidden_command(
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/ping.exe"),
        )
        .args(["-n", "10", "127.0.0.1"])
        .spawn()
        .unwrap();
        let rejected = validate_owner(child.id()).is_err();
        let _ = child.kill();
        let _ = child.wait();
        assert!(rejected);
    }
}
