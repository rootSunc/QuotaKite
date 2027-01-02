//! Wait without polling while leaving the foreground CLI attached to the
//! original console. Only the owner thread reaps or signals that exact child.
use super::*;
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc::SyncSender;
use std::thread;

#[cfg(unix)]
pub fn code(s: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0))
}
#[cfg(windows)]
pub fn code(s: ExitStatus) -> i32 {
    s.code().unwrap_or(1)
}

#[cfg(unix)]
mod native {
    use super::*;
    pub struct Modes(Option<libc::termios>);
    impl Modes {
        pub fn capture() -> Self {
            let mut mode = std::mem::MaybeUninit::uninit();
            // The console attributes are initialized only on success.
            unsafe {
                Self((libc::tcgetattr(0, mode.as_mut_ptr()) == 0).then(|| mode.assume_init()))
            }
        }
        pub fn restore(&self) {
            if let Some(mode) = &self.0 {
                // Restore only the controlling terminal we inherited.
                unsafe {
                    libc::tcsetattr(0, libc::TCSANOW, mode);
                }
            }
        }
    }
    pub fn console() {
        extern "C" fn keep_running(_: i32) {}
        // exec resets caught signals to their default actions in the child.
        unsafe {
            libc::signal(
                libc::SIGINT,
                keep_running as *const () as libc::sighandler_t,
            );
        }
    }
    pub fn on_exit(child: &Child, tx: SyncSender<()>) -> io::Result<()> {
        let pid = child.id();
        thread::Builder::new().spawn(move || {
            let mut status = std::mem::MaybeUninit::uninit();
            // WNOWAIT pins the pid until Child::wait or try_wait reaps it.
            while unsafe {
                libc::waitid(
                    libc::P_PID,
                    pid,
                    status.as_mut_ptr(),
                    libc::WEXITED | libc::WNOWAIT,
                )
            } < 0
            {
                if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    break;
                }
            }
            let _ = tx.try_send(());
        })?;
        Ok(())
    }
}
#[cfg(windows)]
mod native {
    use super::*;
    use std::os::windows::io::{AsHandle, AsRawHandle};
    use windows_sys::Win32::{
        Foundation::HANDLE,
        System::{Console::*, Threading::*},
    };
    pub struct Modes(Vec<(HANDLE, u32)>);
    impl Modes {
        pub fn capture() -> Self {
            // Standard handles are borrowed from the process.
            unsafe {
                Self(
                    [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
                        .into_iter()
                        .filter_map(|id| {
                            let h = GetStdHandle(id);
                            let mut mode = 0;
                            (GetConsoleMode(h, &mut mode) != 0).then_some((h, mode))
                        })
                        .collect(),
                )
            }
        }
        pub fn restore(&self) {
            for &(h, mode) in &self.0 {
                // These handles belong to the same inherited console.
                unsafe {
                    SetConsoleMode(h, mode);
                }
            }
        }
    }
    pub fn console() {
        unsafe extern "system" fn handler(kind: u32) -> i32 {
            i32::from(matches!(kind, CTRL_C_EVENT | CTRL_BREAK_EVENT))
        }
        // A registered handler affects only this process.
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 1);
        }
    }
    pub fn on_exit(child: &Child, tx: SyncSender<()>) -> io::Result<()> {
        let handle = child.as_handle().try_clone_to_owned()?;
        thread::Builder::new().spawn(move || {
            // The owned handle stays live throughout the wait.
            unsafe {
                WaitForSingleObject(handle.as_raw_handle(), INFINITE);
            }
            let _ = tx.try_send(());
        })?;
        Ok(())
    }
}
pub use native::console;
pub struct Running {
    child: Child,
    modes: native::Modes,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
}
impl Running {
    pub fn spawn(cmd: &mut Command, tx: SyncSender<()>) -> io::Result<Self> {
        let modes = native::Modes::capture();
        let child = cmd.spawn()?;
        let running = Self {
            #[cfg(windows)]
            job: qk_providers::command_job(&child),
            child,
            modes,
        };
        native::on_exit(&running.child, tx)?;
        Ok(running)
    }
    pub fn status(&mut self) -> io::Result<Option<i32>> {
        Ok(self.child.try_wait()?.map(code))
    }
    pub fn stop(&mut self) -> io::Result<bool> {
        if self.status()?.is_some() {
            return Ok(false);
        }
        #[cfg(unix)]
        {
            // Never send a group signal to the shell or its other sessions.
            if unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) } != 0 {
                return Ok(false);
            }
        }
        #[cfg(windows)]
        {
            drop(self.job.take());
            if self.status()?.is_none() {
                self.child.kill()?;
            }
        }
        self.child.wait()?;
        self.modes.restore();
        Ok(true)
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.modes.restore();
        }
    }
}
