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
  #[cfg(not(unix))]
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
  #[cfg(unix)]
  {
    // Listening starts before the command does, so a signal that arrives
    // while it starts is passed on instead of ending Dopbase.
    let listener = unix::Listener::new()?;
    let mut command = command;
    if signals == Signals::Group {
      use std::os::unix::process::CommandExt;
      command.as_std_mut().process_group(0);
    }
    let child = spawn(command, program)?;
    listener.wait(child, signals).await
  }
  #[cfg(not(unix))]
  {
    debug_assert_eq!(signals, Signals::Terminal);
    // The console already sent Ctrl+C or Ctrl+Break to the command. Without
    // listeners the same keys would end Dopbase first, before it deletes
    // mounted files or reports the command's exit code.
    let mut interrupt = tokio::signal::windows::ctrl_c()?;
    let mut interrupt_break = tokio::signal::windows::ctrl_break()?;
    let mut child = spawn(command, program)?;
    loop {
      tokio::select! {
        status = child.wait() => return status.context("failed to wait for the command"),
        _ = interrupt.recv() => {}
        _ = interrupt_break.recv() => {}
      }
    }
  }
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
      mut self,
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
