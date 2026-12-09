//! What `dopbase run` starts once the secrets are ready.
//!
//! `-- <command>` is a program and its arguments, as typed. `--command` is
//! one string for a shell, so `$NAME`, `&&` and pipes work inside it: the
//! shell reads the line after Dopbase has put the secrets in its
//! environment. Dopbase never puts a secret value into the string itself.
//!
//! The shell is the one `SHELL` names when that is a shell known to take
//! `-c` the way `sh` does, the same list Doppler uses, and `sh` otherwise.
//! `SHELL` is read from Dopbase's own environment. Stored secrets only ever
//! reach the child, so a secret named `SHELL` can't pick the program.

use std::{collections::HashMap, ffi::OsStr};

use anyhow::{Context, Result, bail};

use super::mount::substitute;

/// Shells that take `-c <string>` the way `sh` does.
#[cfg(unix)]
const KNOWN_SHELLS: [&str; 7] = ["bash", "dash", "zsh", "fish", "ksh", "csh", "tcsh"];

/// The shell used when `SHELL` is unset or names something else.
#[cfg(unix)]
const FALLBACK_SHELL: &str = "sh";

/// What `run` starts.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
  /// `-- <command>`: a program and its arguments, as typed.
  Program(Vec<String>),
  /// `--command`: one string for a shell to read.
  Shell { shell: Shell, script: String },
}

/// The shell that runs a `--command` string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
  /// What gets started: the `SHELL` path, or the fallback name.
  pub program: String,
  /// The program's file name, for the banner and for errors.
  pub name: String,
}

impl Shell {
  /// How a `--command` string reads the variable `key` in this shell,
  /// quoted because a mounted file's path can hold spaces.
  pub fn variable(
    &self,
    key: &str,
  ) -> String {
    if self.name == "cmd" {
      format!("\"%{key}%\"")
    } else {
      format!("\"${key}\"")
    }
  }
}

/// Checks the command flags and works out what to start. It runs before
/// sign-in, so a mistake here costs no network call.
///
/// `mount` holds the `--mount` keys and `shell` the value of `SHELL`.
pub fn resolve(
  command: Vec<String>,
  script: Option<String>,
  mount: &[String],
  shell: Option<&OsStr>,
) -> Result<Launch> {
  let Some(script) = script else {
    return Ok(Launch::Program(command));
  };
  if !command.is_empty() {
    bail!("use --command or a command after --, not both.");
  }
  if script.trim().is_empty() {
    bail!("--command needs a command, such as --command 'npm start'.");
  }
  let shell = shell_from(shell);
  if let Some(key) = bare_placeholder(&script, mount, &shell) {
    bail!(
      "--command doesn't replace {{{key}}}. Write {} instead; it holds the file's path.",
      shell.variable(key)
    );
  }
  Ok(Launch::Shell { shell, script })
}

/// The shell for a `--command` string: the `SHELL` path when its file name
/// is a known shell, otherwise `sh`. A bare name with no `/`, an empty
/// value and a value that isn't text all get `sh`.
#[cfg(unix)]
pub fn shell_from(value: Option<&OsStr>) -> Shell {
  value
    .and_then(OsStr::to_str)
    .and_then(|path| {
      let (_, name) = path.rsplit_once('/')?;
      KNOWN_SHELLS.contains(&name).then(|| Shell {
        program: path.into(),
        name: name.into(),
      })
    })
    .unwrap_or_else(|| Shell {
      program: FALLBACK_SHELL.into(),
      name: FALLBACK_SHELL.into(),
    })
}

/// Windows has no `SHELL`. `cmd /C` runs the string, as in Doppler and
/// Infisical.
#[cfg(not(unix))]
pub fn shell_from(_value: Option<&OsStr>) -> Shell {
  Shell {
    program: "cmd".into(),
    name: "cmd".into(),
  }
}

/// The first mounted key written as `{KEY}` without a `$` in front, in
/// `--mount` order. `{KEY}` is only replaced in arguments after `--`; in a
/// shell string the variable already holds the path. `${KEY}`, `{a,b}` and
/// `{OTHER}` are shell syntax and pass, except under `cmd`, which reads
/// `%KEY%` and leaves `${KEY}` as it is.
pub fn bare_placeholder<'a>(
  script: &str,
  mount: &'a [String],
  shell: &Shell,
) -> Option<&'a str> {
  let expands_dollar_braces = shell.name != "cmd";
  mount.iter().map(String::as_str).find(|key| {
    let placeholder = format!("{{{key}}}");
    script
      .match_indices(&placeholder)
      .any(|(index, _)| !(expands_dollar_braces && script[..index].ends_with('$')))
  })
}

impl Launch {
  /// The shell's name for the run banner. Only `--command` has one.
  pub fn shell_name(&self) -> Option<&str> {
    match self {
      Self::Program(_) => None,
      Self::Shell { shell, .. } => Some(&shell.name),
    }
  }

  /// The process to start, and the name "failed to start …" uses. A
  /// program's arguments get `{KEY}` swapped for the mounted file paths in
  /// `paths`. A shell string is passed as it is.
  pub fn command(
    &self,
    paths: &HashMap<&str, String>,
  ) -> Result<(String, tokio::process::Command)> {
    match self {
      Self::Program(arguments) => {
        let arguments: Vec<String> = arguments
          .iter()
          .map(|argument| substitute(argument, paths))
          .collect();
        let (program, rest) = arguments
          .split_first()
          .context("run requires a child command")?;
        // Dopbase's own PATH picks the program, as SHELL picks the shell,
        // so a stored secret named PATH can't.
        #[cfg(windows)]
        let mut command = match crate::utils::executable::find_on_path(
          program,
          std::env::var_os("PATH").as_deref(),
          Some(&crate::utils::executable::startable_pathext(
            std::env::var_os("PATHEXT").as_deref(),
          )),
        ) {
          Some(found) => tokio::process::Command::new(found),
          None => tokio::process::Command::new(program),
        };
        #[cfg(not(windows))]
        let mut command = tokio::process::Command::new(program);
        command.args(rest);
        Ok((program.clone(), command))
      }
      Self::Shell { shell, script } => {
        let mut command = tokio::process::Command::new(&shell.program);
        #[cfg(unix)]
        command.arg("-c").arg(script);
        #[cfg(not(unix))]
        {
          // `cmd` parses its own command line, so the string goes in as
          // typed instead of being quoted for a C program.
          use std::os::windows::process::CommandExt;
          command.arg("/C");
          command.as_std_mut().raw_arg(script);
        }
        Ok((shell.name.clone(), command))
      }
    }
  }
}
