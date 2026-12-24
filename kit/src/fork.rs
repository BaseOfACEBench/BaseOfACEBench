//! Copies of this process, with the emulated console as it is.

use std::{
    fs::File,
    io::{Read, Write},
    os::fd::FromRawFd,
};

use anyhow::{Context, Result, ensure};
use serde_json::Value;

/// Work that a copy of this process does.
pub struct Copy {
    process: libc::pid_t,
    result: File,
}

/// Start `work` in a copy of this process. The process must have only one thread.
pub fn start(work: impl FnOnce() -> Result<Value>) -> Result<Copy> {
    let mut ends = [0; 2];
    // SAFETY: plain calls. With one thread, the child can go on as normal. It never returns from here.
    unsafe {
        ensure!(libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) == 0, "no pipe");
        let process = libc::fork();
        ensure!(process >= 0, "could not copy the process");
        let (result, mut sender) = (File::from_raw_fd(ends[0]), File::from_raw_fd(ends[1]));
        if process == 0 {
            drop(result);
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            let ok = match done {
                Ok(Ok(value)) => sender.write_all(value.to_string().as_bytes()).is_ok(),
                Ok(Err(e)) => {
                    eprintln!("{e:#}");
                    false
                }
                Err(_) => false,
            };
            libc::_exit(if ok { 0 } else { 1 });
        }
        Ok(Copy { process, result })
    }
}

impl Copy {
    /// Wait for the result. Fails if the copy died, for example because a movie crashed the emulator.
    pub fn wait(mut self) -> Result<Value> {
        let mut text = vec![];
        self.result.read_to_end(&mut text)?;
        let mut status = 0;
        // SAFETY: a plain call on our own child.
        while unsafe { libc::waitpid(self.process, &mut status, 0) } < 0 {
            ensure!(std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted, "lost a process");
        }
        ensure!(status == 0, "the emulator process died");
        serde_json::from_slice(&text).context("the emulator process died")
    }
}
