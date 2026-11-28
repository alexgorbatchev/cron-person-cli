//! OS-owned process groups. Never use PID existence as history liveness.
use crate::runner::{Error, io_error};
use std::io;
use tokio::process::{Child, Command};

#[cfg(unix)]
pub struct Group {
    pid: i32,
    active: bool,
}
#[cfg(unix)]
impl Group {
    pub fn prepare(cmd: &mut Command) {
        cmd.process_group(0);
    }
    pub fn attach(child: &Child) -> Result<Self, Error> {
        Ok(Self {
            pid: child.id().unwrap_or_default() as i32,
            active: true,
        })
    }
    fn signal(&self, signal: i32) -> Result<(), Error> {
        // SAFETY: the saved child ID names the process group created before
        // exec. Negative ID signals the group; no pointer arguments are used.
        if unsafe { libc::kill(-self.pid, signal) } == 0 {
            Ok(())
        } else {
            Err(io_error(io::Error::last_os_error()))
        }
    }
    pub fn terminate(&self) -> Result<(), Error> {
        self.signal(libc::SIGTERM)
    }
    pub fn kill(&self) -> Result<(), Error> {
        self.signal(libc::SIGKILL)
    }
    pub fn close(&mut self) -> Result<(), Error> {
        self.active = false;
        Ok(())
    }
}
#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        if self.active {
            let _ = self.kill();
        }
    }
}

#[cfg(windows)]
pub struct Group {
    pid: u32,
    job: Option<std::os::windows::io::OwnedHandle>,
}
#[cfg(windows)]
impl Group {
    pub fn prepare(cmd: &mut Command) {
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP);
    }
    pub fn attach(child: &Child) -> Result<Self, Error> {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::{
                JobObjects::{AssignProcessToJobObject, CreateJobObjectW},
                Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE},
            },
        };
        // SAFETY: null attributes/name select defaults. The returned handles
        // are owned here, explicitly closed on failure and by Group on success.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io_error(io::Error::last_os_error()).context(b"creating job object"));
            }
            let pid = child.id().unwrap_or_default();
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            let error = if process.is_null() {
                Some(io_error(io::Error::last_os_error()).context(b"opening task process"))
            } else if AssignProcessToJobObject(job, process) == 0 {
                Some(io_error(io::Error::last_os_error()).context(b"assigning task to job object"))
            } else {
                None
            };
            if !process.is_null() {
                CloseHandle(process);
            }
            if let Some(e) = error {
                let close = if CloseHandle(job) == 0 {
                    Some(io_error(io::Error::last_os_error()))
                } else {
                    None
                };
                return Err(match close {
                    Some(close) => e.append(close),
                    None => e,
                });
            }
            Ok(Self {
                pid,
                job: Some(std::os::windows::io::OwnedHandle::from_raw_handle(job)),
            })
        }
    }
    pub fn terminate(&self) -> Result<(), Error> {
        use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
        // SAFETY: a group created with CREATE_NEW_PROCESS_GROUP is addressed
        // by its leader PID. Without a console the job is terminated instead.
        if unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, self.pid) } == 0 {
            self.kill()
        } else {
            Ok(())
        }
    }
    pub fn kill(&self) -> Result<(), Error> {
        use std::os::windows::io::AsRawHandle;
        let job = self
            .job
            .as_ref()
            .map_or(std::ptr::null_mut(), AsRawHandle::as_raw_handle);
        // SAFETY: job is an owned live job handle, exit code is scalar.
        if unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(job, 1) } == 0 {
            Err(io_error(io::Error::last_os_error()))
        } else {
            Ok(())
        }
    }
    pub fn close(&mut self) -> Result<(), Error> {
        use std::os::windows::io::IntoRawHandle;
        let Some(job) = self.job.take() else {
            return Ok(());
        };
        let job = job.into_raw_handle();
        // SAFETY: consume the job handle exactly once, including close failure.
        if unsafe { windows_sys::Win32::Foundation::CloseHandle(job) } == 0 {
            Err(io_error(io::Error::last_os_error()))
        } else {
            Ok(())
        }
    }
}
#[cfg(windows)]
impl Drop for Group {
    fn drop(&mut self) {
        if self.job.is_some() {
            let _ = self.kill();
            let _ = self.close();
        }
    }
}
