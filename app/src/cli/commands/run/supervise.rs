//! Running the command as Dopbase's child, for the runs where Dopbase can't
//! simply replace itself with it.
//!
//! A `--mount` run has files to delete afterwards. A `--command` run with
//! no controlling terminal (CI, systemd, Kubernetes, `docker` without `-t`)
//! has a shell in the middle: in `npm run migrate && npm start`, a stop
//! signal sent to the shell alone ends the shell and leaves the step it was
//! waiting on running. Nobody else signals the whole tree there, so Dopbase
//! stays as the parent, puts the command in a process group of its own and
//! sends every stop, hang-up, interrupt and quit it receives to that group.
//!
//! With a controlling terminal the command stays in Dopbase's process
//! group. The terminal then sends Ctrl-C, Ctrl-\ and window resizes to
//! every process itself, an interactive program such as `ssh` keeps the
//! terminal, and `fg` and `bg` work as they do for any job. Dopbase only
//! passes a stop or hang-up sent to it alone on to the command.

use std::process::ExitStatus;

use anyhow::{Context, Result};

/// How signals reach the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signals {
  /// The command shares Dopbase's process group, and the terminal signals
  /// it directly.
  Terminal,
  /// The command has a process group of its own, and Dopbase signals all
  /// of it.
  Group,
}

impl Signals {
  /// `Terminal` when Dopbase has a controlling terminal, `Group` when it
  /// has none. Asks `/dev/tty`, not stdin: `ssh` and editors open the
  /// terminal even when stdin is redirected.
  #[cfg(unix)]
  pub fn detect() -> Self {
    if std::fs::File::open("/dev/tty").is_ok() {
      Self::Terminal
    } else {
      Self::Group
    }
  }

  /// Windows has no process groups to pass signals through. Ctrl+C and
  /// Ctrl+Break reach every process on the console, the command included.
  #[cfg(windows)]
  pub fn detect() -> Self {
    Self::Terminal
  }
}

/// Starts `command` and waits for it, passing signals on the way `signals`
/// says. `program` names it in "failed to start …".
pub(super) async fn run(
  command: tokio::process::Command,
  program: &str,
  signals: Signals,
) -> Result<ExitStatus> {
  run_then(command, program, signals, || ()).await.0
}

/// [`run`], then `cleanup`, which runs whether the command ran, failed or
/// never started. The listeners stay until `cleanup` is done: on Windows a
/// Ctrl+C that no listener takes ends Dopbase, so a second press would stop
/// it halfway through deleting mounted files.
pub(super) async fn run_then<T>(
  command: tokio::process::Command,
  program: &str,
  signals: Signals,
  cleanup: impl FnOnce() -> T,
) -> (Result<ExitStatus>, T) {
  // Listening starts before the command does, so a signal that arrives
  // while it starts is passed on instead of ending Dopbase.
  #[cfg(unix)]
  let listener = unix::Listener::new();
  #[cfg(windows)]
  let listener = windows::Listener::new();
  let mut listener = match listener {
    Ok(listener) => listener,
    Err(error) => return (Err(error), cleanup()),
  };
  let status = start_and_wait(&mut listener, command, program, signals).await;
  let cleaned = cleanup();
  drop(listener);
  (status, cleaned)
}

#[cfg(unix)]
async fn start_and_wait(
  listener: &mut unix::Listener,
  mut command: tokio::process::Command,
  program: &str,
  signals: Signals,
) -> Result<ExitStatus> {
  if signals == Signals::Group {
    use std::os::unix::process::CommandExt;
    command.as_std_mut().process_group(0);
  }
  let child = spawn(command, program)?;
  listener.wait(child, signals).await
}

#[cfg(windows)]
async fn start_and_wait(
  listener: &mut windows::Listener,
  command: tokio::process::Command,
  program: &str,
  signals: Signals,
) -> Result<ExitStatus> {
  debug_assert_eq!(signals, Signals::Terminal);
  let child = spawn(command, program)?;
  listener.wait(child).await
}

/// Starts the command. The `Command`, which holds the secrets as its
/// environment, is dropped as soon as the child exists.
fn spawn(
  mut command: tokio::process::Command,
  program: &str,
) -> Result<tokio::process::Child> {
  command
    .spawn()
    .with_context(|| format!("failed to start {program}"))
}

#[cfg(unix)]
mod unix {
  use super::Signals;
  use anyhow::{Context, Result};
  use nix::sys::signal::Signal;
  use nix::unistd::Pid;
  use std::process::ExitStatus;
  use tokio::signal::unix::{SignalKind, signal};

  pub(super) struct Listener {
    interrupt: tokio::signal::unix::Signal,
    quit: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
  }

  impl Listener {
    pub(super) fn new() -> Result<Self> {
      Ok(Self {
        interrupt: signal(SignalKind::interrupt())?,
        quit: signal(SignalKind::quit())?,
        terminate: signal(SignalKind::terminate())?,
        hangup: signal(SignalKind::hangup())?,
      })
    }

    pub(super) async fn wait(
      &mut self,
      mut child: tokio::process::Child,
      signals: Signals,
    ) -> Result<ExitStatus> {
      let pid = child
        .id()
        .and_then(|id| i32::try_from(id).ok())
        .map(Pid::from_raw);
      // With a terminal, Ctrl-C and Ctrl-\ already reached the command,
      // so they only keep Dopbase alive to clean up.
      let from_terminal = |signal| (signals == Signals::Group).then_some(signal);
      loop {
        let received = tokio::select! {
          status = child.wait() => return status.context("failed to wait for the command"),
          _ = self.interrupt.recv() => from_terminal(Signal::SIGINT),
          _ = self.quit.recv() => from_terminal(Signal::SIGQUIT),
          _ = self.terminate.recv() => Some(Signal::SIGTERM),
          _ = self.hangup.recv() => Some(Signal::SIGHUP),
        };
        if let (Some(signal), Some(pid)) = (received, pid) {
          forward(pid, signal, signals);
        }
      }
    }
  }

  /// Sends `signal` to the command: its whole process group, which has the
  /// command's pid as its id, or the command alone. It may have just ended,
  /// and then there is nobody to signal.
  fn forward(
    pid: Pid,
    signal: Signal,
    signals: Signals,
  ) {
    let _ = match signals {
      Signals::Group => nix::sys::signal::killpg(pid, signal),
      Signals::Terminal => nix::sys::signal::kill(pid, signal),
    };
  }
}

#[cfg(windows)]
mod windows {
  use crate::cli::output;
  use anyhow::{Context, Result};
  use std::{io, process::ExitStatus, ptr};
  use tokio::signal::windows::{
    CtrlBreak, CtrlC, CtrlClose, CtrlLogoff, CtrlShutdown, ctrl_break, ctrl_c, ctrl_close,
    ctrl_logoff, ctrl_shutdown,
  };
  use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::{
      AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
      JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
      SetInformationJobObject, TerminateJobObject,
    },
  };

  /// Listening starts before the command does, so a key pressed while it
  /// starts can't end Dopbase first.
  pub(super) struct Listener {
    interrupt: CtrlC,
    interrupt_break: CtrlBreak,
    close: CtrlClose,
    logoff: CtrlLogoff,
    shutdown: CtrlShutdown,
  }

  impl Listener {
    pub(super) fn new() -> Result<Self> {
      Ok(Self {
        interrupt: ctrl_c()?,
        interrupt_break: ctrl_break()?,
        close: ctrl_close()?,
        logoff: ctrl_logoff()?,
        shutdown: ctrl_shutdown()?,
      })
    }

    pub(super) async fn wait(
      &mut self,
      mut child: tokio::process::Child,
    ) -> Result<ExitStatus> {
      let job = Job::holding(&child)
        .inspect_err(|error| {
          output::print_warning(&format!(
            "the command may keep running if Dopbase is killed: {error}"
          ));
        })
        .ok();
      loop {
        tokio::select! {
          status = child.wait() => {
            if let Some(job) = job
              && let Err(error) = job.release()
            {
              output::print_warning(&format!(
                "processes the command left running end with Dopbase: {error}"
              ));
            }
            return status.context("failed to wait for the command");
          }
          // The console sent Ctrl+C and Ctrl+Break to the command as well,
          // and the command decides whether to stop. Without these
          // listeners the keys would end Dopbase first, before it deletes
          // mounted files or reports the command's exit code.
          _ = self.interrupt.recv() => {}
          _ = self.interrupt_break.recv() => {}
          _ = self.close.recv() => break,
          _ = self.logoff.recv() => break,
          _ = self.shutdown.recv() => break,
        }
      }
      // Windows ends Dopbase a few seconds after the console closes. Ending
      // the command now leaves that time for deleting the mounted files.
      // Logoff and shutdown only reach a console program that hasn't loaded
      // user32.dll, so those two may never arrive; the next mounted run
      // removes what is left then.
      let ended = match &job {
        Some(job) => job.terminate(),
        None => child.start_kill(),
      };
      if let Err(error) = ended {
        output::print_warning(&format!("could not end the command: {error}"));
      }
      child.wait().await.context("failed to wait for the command")
    }
  }

  /// A Windows job holding the command and every process it starts. While
  /// the job is set to kill on close, Windows ends all of them when its
  /// last handle closes, and Dopbase holds the only handle. So the command
  /// dies with Dopbase however Dopbase ends, a forced kill included, and
  /// can't keep the secrets after the files are gone.
  ///
  /// A process the command starts in the moment between `spawn` and
  /// [`Job::holding`] stays outside the job. Stable std can start a child
  /// suspended, but it doesn't expose the child's main thread to resume it
  /// once it has joined the job, nor the attribute that starts it inside one.
  struct Job(HANDLE);

  // SAFETY: a job handle is a kernel handle, which any thread may use.
  unsafe impl Send for Job {}

  const LIMITS_SIZE: u32 = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;

  impl Job {
    fn holding(child: &tokio::process::Child) -> io::Result<Self> {
      // SAFETY: null attributes and name ask for an unnamed job with the
      // default security.
      let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
      if handle.is_null() {
        return Err(io::Error::last_os_error());
      }
      let job = Self(handle);
      job.kill_on_close(true)?;
      let process = child
        .raw_handle()
        .ok_or_else(|| io::Error::other("the command already ended"))?;
      // SAFETY: the job handle is open, and the process handle stays open
      // while `child` lives.
      if unsafe { AssignProcessToJobObject(job.0, process) } == 0 {
        return Err(io::Error::last_os_error());
      }
      Ok(job)
    }

    fn kill_on_close(
      &self,
      kill: bool,
    ) -> io::Result<()> {
      let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
      if kill {
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
      }
      // SAFETY: `limits` is the structure the information class names, and
      // LIMITS_SIZE is its size.
      let set = unsafe {
        SetInformationJobObject(
          self.0,
          JobObjectExtendedLimitInformation,
          (&raw const limits).cast(),
          LIMITS_SIZE,
        )
      };
      if set == 0 {
        return Err(io::Error::last_os_error());
      }
      Ok(())
    }

    /// Lets the processes the command left running outlive Dopbase, as
    /// they do on macOS and Linux.
    fn release(self) -> io::Result<()> {
      self.kill_on_close(false)
    }

    /// Ends the command and every process it started.
    fn terminate(&self) -> io::Result<()> {
      // SAFETY: the job handle is open.
      if unsafe { TerminateJobObject(self.0, 1) } == 0 {
        return Err(io::Error::last_os_error());
      }
      Ok(())
    }
  }

  impl Drop for Job {
    fn drop(&mut self) {
      // SAFETY: the handle is open and only this value owns it. A failed
      // close leaves nothing to do.
      unsafe { CloseHandle(self.0) };
    }
  }
}

/// The command's own exit code, or 128 plus the signal that ended it, as
/// shells report it.
pub fn exit_code(status: ExitStatus) -> i32 {
  if let Some(code) = status.code() {
    return code;
  }
  #[cfg(unix)]
  {
    use std::os::unix::process::ExitStatusExt;
    if let Some(signal) = status.signal() {
      return 128 + signal;
    }
  }
  1
}
