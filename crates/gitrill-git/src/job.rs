//! Owned process tree for cancellable commands on Windows. Attach before any Git code runs.
#![allow(unsafe_code)]
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::{Child, Command};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::*},
};

pub(super) struct Job(OwnedHandle);

fn owned(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Each caller transfers one freshly created handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

impl Job {
    pub(super) fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        use std::os::windows::process::CommandExt;
        // SAFETY: Default security descriptor, unnamed job.
        let job = Self(owned(unsafe {
            CreateJobObjectW(std::ptr::null(), std::ptr::null())
        })?);
        // creation_flags replaces the flags set by background_command.
        let mut child = command
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()?;
        if let Err(e) = job.attach(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok((child, job))
    }
    fn attach(&self, child: &Child) -> io::Result<()> {
        // SAFETY: Handles remain owned throughout. The suspended process has just its initial
        // thread. The snapshot is read into a correctly sized THREADENTRY32.
        unsafe {
            if AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) == 0 {
                return Err(io::Error::last_os_error());
            }
            let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0))?;
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            let mut found = Thread32First(snapshot.as_raw_handle(), &mut entry);
            while found != 0 {
                if entry.th32OwnerProcessID == child.id() {
                    let thread = owned(OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID))?;
                    if ResumeThread(thread.as_raw_handle()) == u32::MAX {
                        return Err(io::Error::last_os_error());
                    }
                    return Ok(());
                }
                found = Thread32Next(snapshot.as_raw_handle(), &mut entry);
            }
            Err(io::Error::last_os_error())
        }
    }
    pub(super) fn terminate(&self) {
        // SAFETY: Only the child tree assigned to our private job is affected.
        unsafe {
            TerminateJobObject(self.0.as_raw_handle(), 1);
        }
    }
}
