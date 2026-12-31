//! Two anonymous inherited pipes. No DevTools TCP listener or attachment
//! to an existing browser.
use std::{
    io::{self, pipe, PipeReader, PipeWriter},
    process::{Child, Command, Stdio},
};

pub(super) fn spawn(
    cmd: &mut Command,
    landing: &str,
) -> io::Result<(Child, PipeReader, PipeWriter)> {
    let (input, write) = pipe()?;
    let (read, output) = pipe()?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .arg("--remote-debugging-pipe");
    let child = inherit(cmd, input, output, landing)?;
    Ok((child, read, write))
}
#[cfg(unix)]
fn inherit(
    cmd: &mut Command,
    input: PipeReader,
    output: PipeWriter,
    landing: &str,
) -> io::Result<Child> {
    use std::os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    };
    // Keep source descriptors away from both 3 and 4 even if they were
    // initially unused or assigned to opposite pipe ends.
    fn duplicate(fd: i32) -> io::Result<OwnedFd> {
        // SAFETY: fd belongs to a live pipe. fcntl returns a new descriptor.
        let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 5) };
        if copy < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedFd::from_raw_fd(copy) })
    }
    let from = duplicate(input.as_raw_fd())?;
    let to = duplicate(output.as_raw_fd())?;
    // SAFETY: the closure owns the descriptors until spawn finishes. Only
    // async-signal-safe dup2 runs in the child before exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(from.as_raw_fd(), 3) < 0 || libc::dup2(to.as_raw_fd(), 4) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.arg(landing).spawn()
}
#[cfg(windows)]
fn inherit(
    cmd: &mut Command,
    input: PipeReader,
    output: PipeWriter,
    landing: &str,
) -> io::Result<Child> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    let read = input.as_raw_handle();
    let write = output.as_raw_handle();
    cmd.arg(format!(
        "--remote-debugging-io-pipes={},{}",
        read as usize, write as usize
    ));
    for h in [read, write] {
        // SAFETY: these are the two owned child ends. Both drop on every
        // return path. Neither parent end is inheritable.
        if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    cmd.arg(landing).spawn()
}
