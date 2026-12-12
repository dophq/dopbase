use app::server::InstanceLock;

async fn initialize(config: &app::config::ServerConfig) {
  let state = app::server::build_setup_state(config.clone())
    .await
    .unwrap();
  let setup_token = state.setup.read().await.token.clone().unwrap();
  app::modules::bootstrap::service::create(
    &state,
    app::modules::bootstrap::model::BootstrapAdminRequest {
      setup_token,
      email: "root@dopbase.com".into(),
      password: "fixture-password-123".into(),
    },
  )
  .await
  .unwrap();
  state.db.close().await;
}

#[test]
fn duplicate_instance_reports_running_server() {
  let directory = tempfile::TempDir::new().unwrap();
  let database_url = format!("sqlite://{}", directory.path().join("server.db").display());
  let first = InstanceLock::acquire(&database_url).unwrap();
  assert!(first.is_some());
  let result = InstanceLock::acquire(&database_url);
  let message = result
    .err()
    .expect("second server should be rejected")
    .to_string();
  assert!(
    message.contains("Dopbase server is already running"),
    "{message}"
  );
  drop(first);
}

#[test]
fn instance_lock_reports_held_and_released_states() {
  let directory = tempfile::TempDir::new().unwrap();
  let database_url = format!("sqlite://{}", directory.path().join("server.db").display());
  assert!(!InstanceLock::is_held(&database_url).unwrap());

  let lock = InstanceLock::acquire(&database_url).unwrap();
  assert!(InstanceLock::is_held(&database_url).unwrap());

  drop(lock);
  assert!(!InstanceLock::is_held(&database_url).unwrap());
}

#[tokio::test]
async fn failed_bind_does_not_create_configuration_references() {
  let directory = tempfile::TempDir::new().unwrap();
  let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let config = app::config::ServerConfig::load_with_environment(
    &app::config::ServerOverrides {
      data_dir: Some(directory.path().to_path_buf()),
      port: Some(occupied.local_addr().unwrap().port()),
      ..Default::default()
    },
    app::config::EnvironmentOverrides::default(),
  )
  .unwrap();
  initialize(&config).await;
  let error = app::server::serve(config).await.unwrap_err();
  assert!(format!("{error:#}").contains("failed to bind"));
  assert!(!directory.path().join("server.toml").exists());
  assert!(!directory.path().join("dopbase.toml").exists());
}

#[tokio::test]
async fn reference_write_failure_stops_startup_with_the_affected_path() {
  let directory = tempfile::TempDir::new().unwrap();
  let blocked = directory.path().join("blocked");
  std::fs::write(&blocked, b"keep").unwrap();
  let config_path = blocked.join("server.toml");
  let config = app::config::ServerConfig::load_with_environment(
    &app::config::ServerOverrides {
      data_dir: Some(directory.path().to_path_buf()),
      config_path: Some(config_path.clone()),
      port: Some(0),
      ..Default::default()
    },
    app::config::EnvironmentOverrides::default(),
  )
  .unwrap();
  initialize(&config).await;
  let error = app::server::serve(config).await.unwrap_err();
  assert!(format!("{error:#}").contains(&config_path.display().to_string()));
  assert!(!directory.path().join("dopbase.toml").exists());
  assert_eq!(std::fs::read(blocked).unwrap(), b"keep");
}

#[cfg(unix)]
#[test]
fn start_creates_references_in_the_selected_locations() {
  use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
  };

  fn command(data_dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dopbase"));
    for name in app::constants::config::executable_environment_names() {
      command.env_remove(name);
    }
    command
      .arg("--data-dir")
      .arg(data_dir)
      .stdout(Stdio::null())
      .stderr(Stdio::null());
    command
  }

  struct RunningServer(Child);
  impl Drop for RunningServer {
    fn drop(&mut self) {
      let _ = self.0.kill();
      let _ = self.0.wait();
    }
  }

  for custom_config in [false, true] {
    let directory = tempfile::TempDir::new().unwrap();
    let data_dir: PathBuf = directory.path().join("data");
    let config_path = if custom_config {
      directory.path().join("custom/server.toml")
    } else {
      data_dir.join("server.toml")
    };
    assert!(
      command(&data_dir)
        .args(["server", "setup", "--email", "root@dopbase.com", "--config"])
        .arg(&config_path)
        .status()
        .unwrap()
        .success()
    );
    std::fs::remove_file(&config_path).unwrap();
    std::fs::remove_file(data_dir.join("dopbase.toml")).unwrap();
    let mut launch = command(&data_dir);
    launch.args(["server", "start", "--port", "0"]);
    if custom_config {
      launch.arg("--config").arg(&config_path);
    }
    let mut running = RunningServer(launch.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !data_dir.join("dopbase.toml").exists() || !config_path.exists() {
      assert!(
        running.0.try_wait().unwrap().is_none(),
        "the server exited before creating references"
      );
      assert!(
        Instant::now() < deadline,
        "startup did not create references"
      );
      std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
      std::fs::read_to_string(&config_path)
        .unwrap()
        .starts_with("# Dopbase server configuration\n")
    );
    assert!(
      std::fs::read_to_string(data_dir.join("dopbase.toml"))
        .unwrap()
        .starts_with("# Dopbase client configuration\n")
    );
    if custom_config {
      assert!(!data_dir.join("server.toml").exists());
    }
    drop(running);
  }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_server_stops_with_an_error_when_its_data_folder_is_deleted() {
  use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
  };
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  let command = || {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dopbase"));
    for name in app::constants::config::executable_environment_names() {
      command.env_remove(name);
    }
    command.arg("--data-dir").arg(&data_dir);
    command
  };
  assert!(
    command()
      .args(["server", "setup", "--email", "root@dopbase.com"])
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status()
      .unwrap()
      .success()
  );
  let port = std::net::TcpListener::bind("127.0.0.1:0")
    .unwrap()
    .local_addr()
    .unwrap()
    .port();
  let mut server = command()
    .args(["server", "start", "--port", &port.to_string()])
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  let status_url = format!(
    "http://127.0.0.1:{port}{}",
    app::constants::api::bootstrap::STATUS
  );
  let client = reqwest::Client::new();
  let deadline = Instant::now() + Duration::from_secs(10);
  while client.get(&status_url).send().await.is_err() {
    assert!(Instant::now() < deadline, "the server did not start");
    tokio::time::sleep(Duration::from_millis(20)).await;
  }

  std::fs::remove_dir_all(&data_dir).unwrap();
  let _ = client.get(&status_url).send().await;

  let deadline = Instant::now() + Duration::from_secs(10);
  let exit = loop {
    if let Some(exit) = server.try_wait().unwrap() {
      break exit;
    }
    if Instant::now() > deadline {
      server.kill().unwrap();
      panic!("the server kept running after its data folder was deleted");
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
  };
  let mut stderr = String::new();
  std::io::Read::read_to_string(&mut server.stderr.take().unwrap(), &mut stderr).unwrap();
  assert_eq!(exit.code(), Some(1), "{stderr}");
  assert!(stderr.contains("was deleted or replaced"), "{stderr}");
}

#[test]
fn startup_banner_reports_web_ui_state_independently_of_docs() {
  for web_ui_enabled in [false, true] {
    for docs_enabled in [false, true] {
      let banner = app::server::startup_banner(
        "http://localhost:8840/",
        "127.0.0.1:8840",
        std::path::Path::new("/tmp/data"),
        docs_enabled,
        web_ui_enabled,
        false,
      );
      assert!(banner.contains(&format!(
        "Dopbase {}\u{1b}[0m\nKeep control of what they can access.\n\n",
        env!("CARGO_PKG_VERSION")
      )));
      assert!(banner.contains(if web_ui_enabled {
        "Admin UI:   http://localhost:8840"
      } else {
        "Admin UI:   disabled"
      }));
      assert!(banner.contains("API:        http://localhost:8840/api/v1"));
      assert_eq!(banner.contains("API Specs:"), docs_enabled);
    }
  }
}

#[test]
fn startup_banner_says_whether_errors_leave_the_server() {
  let banner = |error_reporting| {
    app::server::startup_banner(
      "http://localhost:8840",
      "127.0.0.1:8840",
      std::path::Path::new("/tmp/data"),
      false,
      true,
      error_reporting,
    )
  };
  assert!(banner(true).contains(
    "Reporting:  errors, traces and logs go to Dopbase (DOPBASE_ERROR_REPORTING=false turns this off)"
  ));
  assert!(!banner(false).contains("Reporting:"), "{}", banner(false));
}
