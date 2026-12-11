use std::{
    fs::File,
    io::{self, Read, Seek},
    process::{Command, ExitStatus, Output, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

pub(crate) const TIMEOUT: Duration = Duration::from_secs(60);

/// Wait for a noninteractive command whose output is redirected to files or
/// discarded. Git can start SSH and credential helpers; cancel the group on Unix.
pub fn wait_for_command(command: &mut Command, timeout: Duration) -> io::Result<ExitStatus> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.stdin(Stdio::null()).spawn()?;
    let failure = match child.wait_timeout(timeout) {
        Ok(Some(status)) => return Ok(status),
        Ok(None) => io::Error::new(io::ErrorKind::TimedOut, "Git transfer timed out"),
        Err(error) => error,
    };
    #[cfg(unix)]
    unsafe {
        // process_group(0) assigns this child's PID as its new group ID.
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(failure)
}

fn read_log(mut file: File) -> io::Result<Vec<u8>> {
    file.rewind()?;
    let mut bytes = Vec::new();
    // Network commands only return diagnostics and a single queried ref.
    file.take(1024 * 1024).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn output(cmd: &mut Command, timeout: Duration) -> io::Result<Output> {
    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    cmd.stdout(stdout.try_clone()?).stderr(stderr.try_clone()?);
    let status = wait_for_command(cmd, timeout)?;
    Ok(Output {
        status,
        stdout: read_log(stdout)?,
        stderr: read_log(stderr)?,
    })
}
