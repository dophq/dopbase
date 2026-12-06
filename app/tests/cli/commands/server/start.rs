#![cfg(unix)]

use super::{command, failure, setup::Running};
use app::{config::sqlite_url, services::db::DbClient};
use serde_json::{Value, json};
use std::{
  fs,
  path::Path,
  process::Stdio,
  time::{Duration, Instant},
};
use tempfile::TempDir;

fn port() -> u16 {
  std::net::TcpListener::bind("127.0.0.1:0")
    .unwrap()
    .local_addr()
    .unwrap()
    .port()
}
async fn healthy(
  base: &str,
  running: &mut Running,
) {
  let client = crate::commands::support::http();
  let deadline = Instant::now() + Duration::from_secs(10);
  loop {
    if let Ok(response) = client.get(format!("{base}/api/v1/health")).send().await
      && response.status().is_success()
    {
      return;
    }
    assert!(
      running.0.try_wait().unwrap().is_none(),
      "server exited before readiness"
    );
    assert!(Instant::now() < deadline, "server did not become ready");
    tokio::time::sleep(Duration::from_millis(20)).await;
  }
}
async fn db(data: &Path) -> DbClient {
  DbClient::connect(&sqlite_url(&data.join("dopbase.db")))
    .await
    .unwrap()
}

#[tokio::test]
async fn initialization_prints_the_password_once_and_later_starts_keep_it() {
  let directory = TempDir::new().unwrap();
  let data = directory.path().join("data");
  let output = directory.path().join("output");
  let port = port().to_string();
  let mut running = Running(
    command(&data)
      .env("DOPBASE_ROOT_EMAIL", "root@dopbase.com")
      .args(["server", "start", "--port", &port])
      .stdout(Stdio::from(fs::File::create(&output).unwrap()))
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
  );
  let base = format!("http://127.0.0.1:{port}");
  healthy(&base, &mut running).await;
  let output = fs::read_to_string(output).unwrap();
  assert_eq!(output.matches("Password (shown once):").count(), 1);
  let password = output
    .lines()
    .find_map(|line| line.strip_prefix("Password (shown once): "))
    .unwrap();
  let client = crate::commands::support::http();
  assert!(
    client
      .post(format!("{base}/api/v1/auth/login"))
      .json(&json!({"email":"root@dopbase.com","password":password,"sessionKind":"cli"}))
      .send()
      .await
      .unwrap()
      .status()
      .is_success()
  );
  let status: Value = client
    .get(format!("{base}/api/v1/bootstrap/status"))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(status["data"]["state"], "ready");
  for file in ["server.toml", "dopbase.toml"] {
    assert!(
      !fs::read_to_string(data.join(file))
        .unwrap()
        .contains(password),
      "password in {file}"
    );
  }

  // A later start ignores DOPBASE_ROOT_EMAIL, even a bad one, and leaves
  // the account as it is.
  drop(running);
  let storage = db(&data).await;
  let before: String = sqlx::query_scalar("SELECT password_hash FROM users")
    .fetch_one(storage.pool())
    .await
    .unwrap();
  storage.close().await;
  let again = directory.path().join("again");
  let mut running = Running(
    command(&data)
      .env("DOPBASE_ROOT_EMAIL", "invalid")
      .args(["server", "start", "--port", &port])
      .stdout(Stdio::from(fs::File::create(&again).unwrap()))
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
  );
  healthy(&base, &mut running).await;
  assert!(
    !fs::read_to_string(again)
      .unwrap()
      .contains("Password (shown once)")
  );
  drop(running);
  let storage = db(&data).await;
  let after: String = sqlx::query_scalar("SELECT password_hash FROM users")
    .fetch_one(storage.pool())
    .await
    .unwrap();
  assert_eq!(before, after);
  storage.close().await;
}

#[test]
fn automatic_start_validates_email_and_failures_before_creating_an_account() {
  for email in ["invalid", ""] {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("missing");
    failure(
      command(&data)
        .env("DOPBASE_ROOT_EMAIL", email)
        .args(["server", "start", "--no-web-ui"])
        .output()
        .unwrap(),
      if email.is_empty() {
        "dopbase server setup"
      } else {
        "DOPBASE_ROOT_EMAIL must contain a valid email address"
      },
    );
    assert!(!data.exists());
  }
  use std::os::unix::ffi::OsStringExt;
  let directory = TempDir::new().unwrap();
  let data = directory.path().join("missing");
  failure(
    command(&data)
      .env(
        "DOPBASE_ROOT_EMAIL",
        std::ffi::OsString::from_vec(vec![0xff]),
      )
      .args(["server", "start"])
      .output()
      .unwrap(),
    "DOPBASE_ROOT_EMAIL must contain a valid UTF-8 email address",
  );
  assert!(!data.exists());
  let directory = TempDir::new().unwrap();
  let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let port = occupied.local_addr().unwrap().port().to_string();
  failure(
    command(directory.path())
      .env("DOPBASE_ROOT_EMAIL", "root@dopbase.com")
      .args(["server", "start", "--port", &port])
      .output()
      .unwrap(),
    "failed to bind",
  );
  assert!(!directory.path().join("dopbase.db").exists());
  assert!(!directory.path().join("server.toml").exists());
}

#[tokio::test]
async fn failed_automatic_credential_delivery_preserves_initialization_and_stops_the_server() {
  let directory = TempDir::new().unwrap();
  let port = port().to_string();
  let (reader, writer) = nix::unistd::pipe().unwrap();
  drop(reader);
  let output = command(directory.path())
    .env("DOPBASE_ROOT_EMAIL", "root@dopbase.com")
    .args(["server", "start", "--port", &port])
    .stdout(Stdio::from(writer))
    .stderr(Stdio::piped())
    .output()
    .unwrap();
  assert_eq!(output.status.code(), Some(1));
  let error = String::from_utf8(output.stderr).unwrap();
  assert!(error.contains("dopbase admin reset-password"), "{error}");
  let storage = db(directory.path()).await;
  let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
    .fetch_one(storage.pool())
    .await
    .unwrap();
  assert_eq!(count, 1);
  storage.close().await;
  assert!(
    !app::server::InstanceLock::is_held(&sqlite_url(&directory.path().join("dopbase.db"))).unwrap()
  );
}

// A stop signal sent as soon as the port accepts connections, before the
// server has finished starting, still ends in a clean shutdown and not in
// the default action that kills the process.
#[tokio::test]
async fn stop_signal_as_soon_as_the_port_opens_shuts_down_cleanly() {
  let directory = TempDir::new().unwrap();
  let data = directory.path().join("data");
  let port = port().to_string();
  let mut running = Running(
    command(&data)
      .env("DOPBASE_ROOT_EMAIL", "root@dopbase.com")
      .args(["server", "start", "--port", &port])
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
  );
  let deadline = Instant::now() + Duration::from_secs(10);
  while std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_err() {
    assert!(
      running.0.try_wait().unwrap().is_none(),
      "server exited before it opened the port"
    );
    assert!(Instant::now() < deadline, "server did not open the port");
    std::thread::sleep(Duration::from_millis(1));
  }

  nix::sys::signal::kill(
    nix::unistd::Pid::from_raw(running.0.id() as i32),
    nix::sys::signal::Signal::SIGTERM,
  )
  .unwrap();
  let status = running.0.wait().unwrap();
  assert!(status.success(), "{status}");
}

// `shutdown_grace_seconds` bounds the wait for open requests. A client that
// sends half a request and stalls must not hold the server past it.
#[tokio::test]
async fn shutdown_stops_waiting_for_a_stalled_request_after_the_grace_period() {
  use std::io::Write;

  let directory = TempDir::new().unwrap();
  let data = directory.path().join("data");
  let port = port().to_string();
  let mut running = Running(
    command(&data)
      .env("DOPBASE_ROOT_EMAIL", "root@dopbase.com")
      .env("DOPBASE_SHUTDOWN_GRACE_SECONDS", "1")
      .args(["server", "start", "--port", &port])
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .spawn()
      .unwrap(),
  );
  let base = format!("http://127.0.0.1:{port}");
  healthy(&base, &mut running).await;

  // The whole head and one byte of a 64-byte body, then nothing.
  let mut stalled = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
  stalled
    .write_all(
      b"POST /api/v1/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 64\r\n\r\n{",
    )
    .unwrap();
  tokio::time::sleep(Duration::from_millis(200)).await;

  nix::sys::signal::kill(
    nix::unistd::Pid::from_raw(running.0.id() as i32),
    nix::sys::signal::Signal::SIGTERM,
  )
  .unwrap();
  let deadline = Instant::now() + Duration::from_secs(8);
  let status = loop {
    if let Some(status) = running.0.try_wait().unwrap() {
      break status;
    }
    assert!(
      Instant::now() < deadline,
      "the server was still waiting for the stalled request"
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
  };
  assert!(status.success(), "{status}");
  drop(stalled);
}
