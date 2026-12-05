mod setup;
mod start;

use app::constants::config::executable_environment_names;
use serde_json::Value;
use std::{
  path::Path,
  process::{Command, Output},
};
use tempfile::TempDir;

fn command(data_dir: &Path) -> Command {
  let mut command = Command::new(env!("CARGO_BIN_EXE_dopbase"));
  for name in executable_environment_names() {
    command.env_remove(name);
  }
  command.env("NO_COLOR", "1");
  command.arg("--data-dir").arg(data_dir);
  command
}

fn success(output: Output) -> Value {
  assert!(
    output.status.success(),
    "command failed: {}",
    String::from_utf8_lossy(&output.stderr)
  );
  serde_json::from_slice(&output.stdout).unwrap()
}

fn failure(
  output: Output,
  message: &str,
) {
  assert_eq!(output.status.code(), Some(1));
  assert!(output.stdout.is_empty());
  assert!(
    String::from_utf8_lossy(&output.stderr).contains(message),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
}

/// A notice for a command that managed the background server: exit 1, an
/// `Info:` on stderr, and nothing else.
fn removed_notice(
  output: Output,
  expected: &str,
) -> String {
  assert_eq!(output.status.code(), Some(1));
  assert!(output.stdout.is_empty());
  let notice = String::from_utf8(output.stderr).unwrap();
  assert!(notice.starts_with("Info:"), "{notice}");
  assert!(notice.contains(expected), "{notice}");
  assert!(!notice.contains("Error:"), "{notice}");
  notice
}

const BACKGROUND_GONE: &str = "no longer runs the server in the background";

#[test]
fn removed_commands_print_a_notice_without_creating_state() {
  let directory = TempDir::new().unwrap();
  let data_dir = directory.path().join("missing");
  let cases: [(&[&str], &str, Option<&str>); 9] = [
    (
      &["up", "--port", "9000", "--docs"],
      BACKGROUND_GONE,
      Some("dopbase server start"),
    ),
    (
      &["start", "--background"],
      BACKGROUND_GONE,
      Some("dopbase server start"),
    ),
    (
      &["start", "-b", "--port", "9000"],
      BACKGROUND_GONE,
      Some("dopbase server start"),
    ),
    (&["stop"], "`dopbase server stop` was removed", None),
    (
      &["stop", "--timeout", "30"],
      "`dopbase server stop` was removed",
      None,
    ),
    (
      &["down", "--timeout", "30"],
      "`dopbase server stop` was removed",
      None,
    ),
    (
      &["restart", "--timeout", "30"],
      "`dopbase server restart` was removed",
      Some("dopbase server start"),
    ),
    (
      &["logs", "--watch"],
      "`dopbase server logs` was removed",
      None,
    ),
    (
      &["logs", "--lines", "50", "--clean"],
      "`dopbase server logs` was removed",
      None,
    ),
  ];
  for (args, expected, replacement) in cases {
    let notice = removed_notice(
      command(&data_dir)
        .arg("server")
        .args(args)
        .env("DOPBASE_PORT", "invalid")
        .output()
        .unwrap(),
      expected,
    );
    assert!(!notice.contains("kill"), "{notice}");

    let output = command(&data_dir)
      .args(["--json", "server"])
      .args(args)
      .output()
      .unwrap();
    assert_eq!(output.status.code(), Some(1), "{args:?}");
    assert!(output.stderr.is_empty());
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["success"], false);
    assert!(value.get("error").is_none());
    assert!(value["info"].get("running_pid").is_none());
    assert!(
      value["info"]["message"]
        .as_str()
        .unwrap()
        .contains(expected)
    );
    match replacement {
      Some(replacement) => {
        assert_eq!(value["info"]["code"], "COMMAND_REPLACED");
        assert_eq!(value["info"]["replacement"], replacement);
      }
      None => {
        assert_eq!(value["info"]["code"], "COMMAND_REMOVED");
        assert!(value["info"].get("replacement").is_none());
      }
    }

    let colored = command(&data_dir)
      .arg("server")
      .args(args)
      .env_remove("NO_COLOR")
      .env("CLICOLOR_FORCE", "1")
      .output()
      .unwrap();
    assert_eq!(colored.status.code(), Some(1));
    assert!(colored.stdout.is_empty());
    let notice = String::from_utf8(colored.stderr).unwrap();
    assert!(notice.contains("\x1b[34mInfo:"), "{notice:?}");
    assert!(!notice.contains("\x1b[31m"));
    assert!(!data_dir.exists(), "{args:?}");

    // `--json` after the command and its old flags works too, as old
    // scripts wrote it.
    let output = command(&data_dir)
      .arg("server")
      .args(args)
      .arg("--json")
      .output()
      .unwrap();
    assert_eq!(output.status.code(), Some(1), "{args:?}");
    assert!(output.stderr.is_empty(), "{args:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["success"], false, "{args:?}");
  }
}

#[test]
fn help_lists_current_commands_and_hides_the_removed_ones() {
  let directory = TempDir::new().unwrap();
  let output = command(directory.path())
    .args(["server", "--help"])
    .output()
    .unwrap();
  assert!(output.status.success());
  let help = String::from_utf8(output.stdout).unwrap();
  for command in ["setup", "start", "status"] {
    assert!(
      help
        .lines()
        .any(|line| line.starts_with(&format!("  {command} "))),
      "{help}"
    );
  }
  for removed in ["stop", "restart", "logs", "up", "down"] {
    assert!(
      !help
        .lines()
        .any(|line| line.starts_with(&format!("  {removed} "))),
      "{help}"
    );
    assert!(!help.contains(&format!("server {removed}")), "{help}");
  }
  let output = command(directory.path())
    .args(["server", "start", "--help"])
    .output()
    .unwrap();
  assert!(output.status.success());
  let help = String::from_utf8(output.stdout).unwrap();
  assert!(!help.contains("--background"), "{help}");
  assert!(help.contains("Docker or systemd"), "{help}");

  for (removed, expected) in [
    ("stop", "was removed"),
    ("restart", "was removed"),
    ("logs", "was removed"),
    ("up", BACKGROUND_GONE),
    ("down", "was removed"),
  ] {
    let output = command(directory.path())
      .args(["server", removed, "--help"])
      .output()
      .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains(expected), "{help}");
  }
}

/// The PID file a 0.2.1 background server wrote, held the way that server
/// held it: locked for as long as it lives.
#[cfg(unix)]
fn older_background_server(
  data_dir: &Path,
  pid: u32,
) -> std::fs::File {
  let path = data_dir.join("dopbase.pid");
  std::fs::write(
    &path,
    serde_json::json!({
      "pid": pid,
      "started_at": "2026-11-01T00:00:00+00:00",
      "version": "0.2.1",
      "bind_address": "127.0.0.1:8840",
      "public_url": "http://localhost:8840",
    })
    .to_string(),
  )
  .unwrap();
  let file = std::fs::OpenOptions::new()
    .read(true)
    .write(true)
    .open(&path)
    .unwrap();
  file.try_lock().unwrap();
  file
}

// Someone who upgrades with a 0.2.1 background server still running has no
// `server stop` any more, so every command that meets it names the process.
#[cfg(unix)]
#[test]
fn an_older_background_server_that_still_runs_is_named_by_its_pid() {
  let directory = TempDir::new().unwrap();
  let url = app::config::sqlite_url(&directory.path().join("dopbase.db"));
  let instance = app::server::InstanceLock::acquire(&url).unwrap();
  let older = older_background_server(directory.path(), 4242);

  for action in ["stop", "restart", "down"] {
    let notice = removed_notice(
      command(directory.path())
        .args(["server", action])
        .output()
        .unwrap(),
      "was removed",
    );
    assert!(notice.contains("Stop it with `kill 4242`"), "{notice}");
  }
  let value: Value = serde_json::from_slice(
    &command(directory.path())
      .args(["--json", "server", "stop"])
      .output()
      .unwrap()
      .stdout,
  )
  .unwrap();
  assert_eq!(value["info"]["running_pid"], 4242);

  let status = success(
    command(directory.path())
      .args(["--json", "server", "status"])
      .output()
      .unwrap(),
  );
  assert_eq!(status["status"], "running");
  assert_eq!(status["mode"], "background");
  assert_eq!(status["pid"], 4242);
  let output = command(directory.path())
    .args(["server", "status"])
    .output()
    .unwrap();
  assert!(output.status.success());
  let text = String::from_utf8(output.stdout).unwrap();
  assert!(text.contains("Stop with:  kill 4242"), "{text}");

  let output = command(directory.path())
    .args(["server", "start", "--port", "0"])
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(1));
  let error = String::from_utf8(output.stderr).unwrap();
  assert!(error.contains("already running"), "{error}");
  assert!(error.contains("Stop it with `kill 4242`"), "{error}");

  // Once that server is gone its PID file is a leftover and names nothing.
  drop(older);
  drop(instance);
  let notice = removed_notice(
    command(directory.path())
      .args(["server", "stop"])
      .output()
      .unwrap(),
    "was removed",
  );
  assert!(!notice.contains("kill"), "{notice}");
  let output = command(directory.path())
    .args(["--json", "server", "status"])
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(1));
  let status: Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(status["status"], "stopped");
  assert!(status.get("pid").is_none());
}

#[test]
fn server_status_reports_a_running_server() {
  let directory = TempDir::new().unwrap();
  let url = app::config::sqlite_url(&directory.path().join("dopbase.db"));
  let _lock = app::server::InstanceLock::acquire(&url).unwrap();
  let status = success(
    command(directory.path())
      .args(["--json", "server", "status"])
      .output()
      .unwrap(),
  );
  assert_eq!(status["status"], "running");
  assert_eq!(status["mode"], "foreground");
  assert!(status.get("pid").is_none());
  let output = command(directory.path())
    .args(["server", "status"])
    .output()
    .unwrap();
  assert!(output.status.success());
  assert!(
    String::from_utf8(output.stdout)
      .unwrap()
      .starts_with("Server:     running\n")
  );
  assert!(app::server::InstanceLock::is_held(&url).unwrap());
}

#[test]
fn server_status_reports_a_stopped_data_directory() {
  let directory = tempfile::TempDir::new().unwrap();
  let output = Command::new(env!("CARGO_BIN_EXE_dopbase"))
    .args([
      "--data-dir",
      directory.path().to_str().unwrap(),
      "--json",
      "server",
      "status",
    ])
    .output()
    .unwrap();

  assert_eq!(output.status.code(), Some(1));
  let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(value["status"], "stopped");
  assert_eq!(value["mode"], serde_json::Value::Null);
  assert!(!directory.path().join("dopbase.db.lock").exists());
}

#[tokio::test]
async fn server_commands_reject_inapplicable_global_options() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().to_str().unwrap();
  let cases: &[(&[&str], &str)] = &[
    (
      &[
        "dopbase",
        "--data-dir",
        data_dir,
        "--server",
        "http://localhost:8840",
        "server",
        "status",
      ],
      "--server cannot be used with local `dopbase server` commands",
    ),
    (
      &[
        "dopbase",
        "--data-dir",
        data_dir,
        "--json",
        "server",
        "start",
      ],
      "--json cannot be used with `dopbase server start`",
    ),
  ];

  for (arguments, expected) in cases {
    let cli = app::cli::args::Cli::try_parse_from(*arguments).unwrap();
    let error = app::cli::commands::execute(cli)
      .await
      .unwrap_err()
      .to_string();
    assert_eq!(error, *expected, "{arguments:?}");
  }
}

use clap::Parser;
