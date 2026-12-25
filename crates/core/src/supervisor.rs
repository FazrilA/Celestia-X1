//! Supervise the UI process without taking ownership of apps it launches.

use anyhow::{Context, Result};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::{Child, Command};
use tracing::{info, warn};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
};

pub struct UiSupervisor {
    job: HANDLE,
    child: Option<Child>,
    low_memory_render_loop: bool,
}

unsafe impl Send for UiSupervisor {}

impl UiSupervisor {
    pub fn new(low_memory_render_loop: bool) -> Result<Self> {
        unsafe {
            let job = CreateJobObjectW(None, None).context("CreateJobObjectW failed")?;
            let supervisor = Self {
                job,
                child: None,
                low_memory_render_loop,
            };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            // ShellExecuteEx in the UI (e.g. taskbar Recent) cannot request explicit breakaway.
            info.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .context("SetInformationJobObject for UI failed")?;
            Ok(supervisor)
        }
    }

    pub fn spawn_ui(&mut self, ui_exe: &Path, extra_args: &[&str]) -> Result<()> {
        if !ui_exe.exists() {
            warn!(
                "UI executable not found at {}",
                ui_exe.display()
            );
            anyhow::bail!("UI executable not found at {}", ui_exe.display());
        }

        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new(ui_exe);
        if self.low_memory_render_loop {
            command.env("QSG_RENDER_LOOP", "basic");
        }
        let child = command
            .args(extra_args)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .with_context(|| format!("failed to spawn UI at {}", ui_exe.display()))?;

        let raw = HANDLE(child.as_raw_handle() as *mut _);
        unsafe {
            match AssignProcessToJobObject(self.job, raw) {
                Ok(()) => info!("Attached UI (PID {}) to Job Object", child.id()),
                Err(err) => warn!("AssignProcessToJobObject failed (UI still running): {err:?}"),
            }
        }
        self.child = Some(child);
        Ok(())
    }

    pub fn terminate_ui(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for UiSupervisor {
    fn drop(&mut self) {
        self.terminate_ui();
        unsafe {
            let _ = CloseHandle(self.job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Foundation::{BOOL, WAIT_OBJECT_0};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::JobObjects::IsProcessInJob;
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn wait_for(path: &Path) {
        let start = Instant::now();
        while !path.exists() {
            assert!(
                start.elapsed().as_secs() < 10,
                "timeout: {}",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn launcher_child_survives_ui_job_close() -> Result<()> {
        // Re-enter only this test as the UI and the shortcut target. --skip accepts a free string.
        let name = "supervisor::tests::launcher_child_survives_ui_job_close";
        let exe = std::env::current_exe()?;
        let dir = |pid| std::env::temp_dir().join(format!("celestia launch test {pid}"));
        match std::env::args().last().as_deref() {
            Some("fake UI") => {
                assert_eq!(std::env::var("QSG_RENDER_LOOP")?, "basic");
                let folder = dir(std::process::id());
                wait_for(&folder.join("go"));
                let shortcut = folder.join("App & tools.lnk");
                unsafe {
                    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
                    let link: IShellLinkW =
                        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                    link.SetPath(&HSTRING::from(exe.as_os_str()))?;
                    link.SetArguments(&HSTRING::from(format!(
                        "--exact {name} --skip \"app & tools\""
                    )))?;
                    link.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
                    link.SetShowCmd(SW_HIDE)?;
                    link.cast::<IPersistFile>()?
                        .Save(&HSTRING::from(shortcut.as_os_str()), true)?;
                    drop(link);
                    let result = crate::launcher::shell_launch(shortcut.to_str().unwrap(), false);
                    CoUninitialize();
                    result?;
                }
                std::thread::sleep(Duration::from_secs(15));
                return Ok(());
            }
            Some("app & tools") => {
                assert!(Path::new("go").is_file());
                fs::write("started", [])?;
                wait_for(Path::new("closed"));
                // Windows holds the working directory open until the process leaves it.
                let folder = std::env::current_dir()?;
                std::env::set_current_dir(std::env::temp_dir())?;
                fs::write(folder.join("survived"), [])?;
                return Ok(());
            }
            _ => {}
        }
        let mut supervisor = UiSupervisor::new(true)?;
        supervisor.spawn_ui(&exe, &["--exact", name, "--skip", "fake UI"])?;
        let ui = supervisor.child.take().unwrap();
        let mut attached = BOOL::default();
        unsafe { IsProcessInJob(HANDLE(ui.as_raw_handle()), supervisor.job, &mut attached)? };
        assert!(attached.as_bool());
        let folder = dir(ui.id());
        fs::create_dir(&folder)?;
        fs::write(folder.join("go"), [])?;
        wait_for(&folder.join("started"));
        drop(supervisor);
        let exit = unsafe { WaitForSingleObject(HANDLE(ui.as_raw_handle()), 5000) };
        assert_eq!(exit, WAIT_OBJECT_0);
        fs::write(folder.join("closed"), [])?;
        wait_for(&folder.join("survived"));
        fs::remove_dir_all(folder)?;
        Ok(())
    }
}
