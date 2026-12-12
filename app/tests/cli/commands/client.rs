use app::cli::{
  client::{Credential, CredentialSource},
  commands::{insecure_transport_warning, server_switch_confirmed, status_document},
  local_config::{ClientConfig, ResolvedServer, ServerSource},
};
use tempfile::TempDir;
fn server(directory: &TempDir) -> ResolvedServer {
  ResolvedServer {
    url: "https://example.dopbase.dev".into(),
    source: ServerSource::Config,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig {
      server: Some("https://example.dopbase.dev".into()),
      environment: Some("env_default".into()),
      ..ClientConfig::default()
    },
    project_file: None,
  }
}

#[test]
fn insecure_transport_warning_names_the_server_and_the_risk() {
  assert_eq!(
    insecure_transport_warning("http://192.168.1.20:8840"),
    "Plain HTTP does not encrypt traffic to http://192.168.1.20:8840. Credentials and secrets could be exposed. Use HTTPS whenever possible."
  );
}

#[test]
fn server_switch_requires_an_explicit_yes_answer() {
  for accepted in ["y", "Y", "yes", "YES", " yes "] {
    assert!(server_switch_confirmed(accepted), "{accepted:?}");
  }
  for rejected in ["", "n", "no", "true", "1", "switch"] {
    assert!(!server_switch_confirmed(rejected), "{rejected:?}");
  }
}

#[test]
fn status_includes_cached_admin_email_and_default_environment() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let credential = Credential {
    token: Some("dbc_secret-token".into()),
    source: CredentialSource::EncryptedSession,
    email: Some("admin@dopbase.com".into()),
    ..Default::default()
  };

  let value = status_document(&server, &credential, true, Some("Member"));
  assert_eq!(value["authentication"], "encrypted_session");
  assert_eq!(value["identity"], "admin");
  assert_eq!(value["role"], "Member");
  assert_eq!(value["email"], "admin@dopbase.com");
  assert_eq!(value["environment"], "env_default");
  assert_eq!(value["server_status"], "connected");
  assert_eq!(value["status_source"], "live");
  assert!(!value.to_string().contains("dbc_secret-token"));
}

#[test]
fn status_identifies_an_encrypted_runner_token() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let token = "dbs_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
  let credential = Credential {
    token: Some(token.into()),
    source: CredentialSource::EncryptedSession,
    email: None,
    ..Default::default()
  };

  let value = status_document(&server, &credential, true, None);
  assert_eq!(value["authentication"], "encrypted_session");
  assert_eq!(value["identity"], "runner");
  assert!(value["role"].is_null());
  assert!(value["email"].is_null());
  assert!(!value.to_string().contains(token));
}

#[test]
fn status_identifies_environment_token_types_without_exposing_tokens() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  for (token, identity) in [
    ("dbc_admin-secret", "human"),
    ("dbs_runner-secret", "runner"),
    ("dpa_agent-secret", "ai_agent"),
    ("dpp_personal-secret", "personal_token"),
    ("other-secret", "unknown"),
  ] {
    let credential = Credential {
      token: Some(token.into()),
      source: CredentialSource::Environment,
      email: None,
      ..Default::default()
    };

    let value = status_document(&server, &credential, true, None);
    assert_eq!(value["identity"], identity);
    assert!(value["email"].is_null());
    assert!(!value.to_string().contains(token));
  }
}

#[test]
fn status_reports_no_identity_without_credentials() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory);
  server.config.environment = None;
  let credential = Credential {
    token: None,
    source: CredentialSource::None,
    email: None,
    ..Default::default()
  };

  let value = status_document(&server, &credential, false, None);
  assert_eq!(value["identity"], "none");
  assert!(value["role"].is_null());
  assert!(value["email"].is_null());
  assert!(value["environment"].is_null());
  assert_eq!(value["server_status"], "offline");
  assert_eq!(value["status_source"], "cache");
}

#[tokio::test(flavor = "multi_thread")]
async fn status_reports_the_role_and_how_the_cli_signed_in() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  assert_eq!(fixture.json(&["status"]).await["role"], "Root");

  fixture.sign_in_member().await;
  let member = fixture.json(&["status"]).await;
  assert_eq!(member["identity"], "admin");
  assert_eq!(member["role"], "Member");
  let human = fixture.run(&["status"]).await;
  assert!(human.status.success());
  let text = String::from_utf8_lossy(&human.stdout);
  assert!(text.contains("dopbase login (saved session)"), "{text}");
  assert!(text.contains("Role:") && text.contains("Member"), "{text}");
  assert!(!text.contains("Identity:"), "{text}");

  let token = fixture.agent_token().await;
  let mut agent = fixture.command();
  agent
    .env("DOPBASE_TOKEN", token["plaintextToken"].as_str().unwrap())
    .args(["status"]);
  let agent = super::support::output(agent, None).await;
  let text = String::from_utf8_lossy(&agent.stdout);
  // Agent tokens share the personal prefix; the owner gives them away.
  assert!(text.contains("AI agent token (DOPBASE_TOKEN)"), "{text}");
  assert!(
    text.contains("AI agent (the token may reach less, run dopbase access)"),
    "{text}"
  );
  assert!(text.contains("metadata-agent"), "{text}");
  assert!(text.contains("Owner:"), "{text}");
  let mut agent = fixture.command();
  agent
    .env("DOPBASE_TOKEN", token["plaintextToken"].as_str().unwrap())
    .args(["--json", "status"]);
  let agent = super::support::success(&super::support::output(agent, None).await);
  assert_eq!(agent["identity"], "ai_agent");
  assert!(agent["owner"].is_string(), "{agent}");
  fixture.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn dopbase_server_picks_the_server() {
  use super::support::{command, output, success};
  let directory = TempDir::new().unwrap();
  let mut status = command(directory.path());
  status
    .env("DOPBASE_SERVER", "http://127.0.0.1:9")
    .args(["--json", "status"]);
  let value = success(&output(status, None).await);
  assert_eq!(value["server"], "http://127.0.0.1:9");
  assert_eq!(value["server_source"], "environment");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_leftover_config_toml_is_ignored() {
  use super::support::{command, output, success};
  let directory = TempDir::new().unwrap();
  // An older Dopbase writes `config.toml` again when it runs after a newer one.
  let leftover = directory.path().join("config.toml");
  std::fs::write(
    &leftover,
    "version = 1\nserver_url = 'http://127.0.0.1:8'\n",
  )
  .unwrap();
  std::fs::write(
    directory.path().join("dopbase.toml"),
    "server = 'http://127.0.0.1:9'\n",
  )
  .unwrap();
  let mut status = command(directory.path());
  status.args(["--json", "status"]);
  let value = success(&output(status, None).await);
  assert_eq!(value["server"], "http://127.0.0.1:9");
  assert!(leftover.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_old_server_variable_is_refused_with_its_new_name() {
  use super::support::{command, failure, output};
  let directory = TempDir::new().unwrap();
  let mut status = command(directory.path());
  status
    .env("DOPBASE_URL", "http://127.0.0.1:9")
    .args(["status"]);
  failure(
    &output(status, None).await,
    "DOPBASE_URL was renamed to DOPBASE_SERVER",
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connection_switch_preserves_state_until_confirmed() {
  use super::support::{Fixture, command, failure, output, success, terminal::Terminal};
  let fixture = Fixture::new().await;
  let destination = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "default", &id]).await;
  let mut config = app::cli::local_config::read(&fixture.client_dir.join("dopbase.toml")).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&fixture.client_dir.join("dopbase.toml"), &config).unwrap();
  let mut same = command(&fixture.client_dir);
  same.args(["--json", "connect", &fixture.url]);
  assert_eq!(success(&output(same, None).await)["changed"], false);
  let config_path = fixture.client_dir.join("dopbase.toml");
  let before = std::fs::read(&config_path).unwrap();
  let session_before = std::fs::read(fixture.login_file()).unwrap();
  let mut overridden = command(&fixture.client_dir);
  overridden
    .env("DOPBASE_SERVER", &fixture.url)
    .args(["connect", &destination.url]);
  failure(&output(overridden, None).await, "DOPBASE_SERVER is set");
  let mut refused = command(&fixture.client_dir);
  refused.args(["connect", &destination.url]);
  let mut terminal = Terminal::new(refused);
  terminal.reply("Continue?", "n\r");
  assert_eq!(terminal.finish().code(), Some(130));
  assert_eq!(std::fs::read(&config_path).unwrap(), before);
  assert_eq!(std::fs::read(fixture.login_file()).unwrap(), session_before);
  let mut accepted = command(&fixture.client_dir);
  accepted.args(["connect", &destination.url]);
  let mut terminal = Terminal::new(accepted);
  terminal.reply("Continue?", "y\r");
  assert!(terminal.finish().success());
  let config = app::cli::local_config::read(&config_path).unwrap();
  assert_eq!(config.server.as_deref(), Some(destination.url.as_str()));
  assert!(config.environment.is_none());
  // Logins are kept per server, so switching away doesn't remove this one.
  assert_eq!(std::fs::read(fixture.login_file()).unwrap(), session_before);
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_yes_switches_servers_without_a_terminal() {
  use super::support::{Fixture, command, output, success};
  let fixture = Fixture::new().await;
  let destination = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "default", &id]).await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();

  let mut connect = command(&fixture.client_dir);
  connect.args(["--json", "connect", "--yes", &destination.url]);
  let result = success(&output(connect, None).await);

  assert_eq!(result["changed"], true);
  let config = app::cli::local_config::read(&config_path).unwrap();
  assert_eq!(config.server.as_deref(), Some(destination.url.as_str()));
  assert!(config.environment.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_without_a_terminal_or_yes_leaves_the_server_alone() {
  use super::support::{Fixture, command, failure, output};
  let fixture = Fixture::new().await;
  let destination = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let before = std::fs::read(&config_path).unwrap();

  let mut connect = command(&fixture.client_dir);
  connect.args(["connect", &destination.url]);
  failure(
    &output(connect, None).await,
    "Pass --yes for non-interactive use",
  );

  assert_eq!(std::fs::read(&config_path).unwrap(), before);
}

/// Holds the instance lock for the client's data directory, the way a
/// foreground `dopbase server start` would.
#[cfg(unix)]
fn hold_foreground_lock(data_dir: &std::path::Path) -> app::server::InstanceLock {
  let config = app::config::ServerConfig::load(&app::config::ServerOverrides {
    data_dir: Some(data_dir.to_path_buf()),
    ..app::config::ServerOverrides::default()
  })
  .unwrap();
  app::server::InstanceLock::acquire(&config.database_url)
    .unwrap()
    .unwrap()
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_ignores_a_foreground_server_it_is_not_leaving() {
  use super::support::{Fixture, command, terminal::Terminal};
  let fixture = Fixture::new().await;
  let destination = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let before = std::fs::read(&config_path).unwrap();
  let _lock = hold_foreground_lock(&fixture.client_dir);

  let mut connect = command(&fixture.client_dir);
  connect.args(["connect", &destination.url]);
  let mut terminal = Terminal::new(connect);
  terminal.reply("Continue?", "n\r");
  assert_eq!(terminal.finish().code(), Some(130));
  assert_eq!(std::fs::read(&config_path).unwrap(), before);
}

/// A loopback URL with nothing listening on it.
#[cfg(unix)]
fn unused_local_url() -> String {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  format!("http://{}", listener.local_addr().unwrap())
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_local_works_while_the_local_instance_is_offline() {
  use super::support::{Fixture, command, terminal::Terminal};
  let fixture = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let local_url = unused_local_url();

  let mut connect = command(&fixture.client_dir);
  connect
    .env("DOPBASE_PUBLIC_URL", &local_url)
    .args(["connect", "local"]);
  let mut terminal = Terminal::new(connect);
  terminal.reply("Continue?", "y\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert!(
    terminal
      .transcript
      .contains(&format!("No server is running at {local_url} yet")),
    "{}",
    terminal.transcript
  );
  // `local` follows the instance's public URL, so a non-default one is saved.
  let config = app::cli::local_config::read(&config_path).unwrap();
  assert_eq!(config.server.as_deref(), Some(local_url.as_str()));
  assert!(fixture.login_file().exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_skips_the_live_check_only_for_this_machines_instance() {
  use super::support::{Fixture, command, failure, output, terminal::Terminal};
  let fixture = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let before = std::fs::read(&config_path).unwrap();
  let local_url = unused_local_url();

  // No instance lives in this data directory yet, so the URL is just an
  // address that cannot be reached.
  let mut unreachable = command(&fixture.client_dir);
  unreachable
    .env("DOPBASE_PUBLIC_URL", &local_url)
    .args(["connect", &local_url]);
  failure(
    &output(unreachable, None).await,
    &format!("Could not connect to Dopbase at {local_url}"),
  );
  assert_eq!(std::fs::read(&config_path).unwrap(), before);

  // Once the data directory holds the instance's database, its own URL is
  // accepted while the server is stopped.
  let server_config = app::config::ServerConfig::load(&app::config::ServerOverrides {
    data_dir: Some(fixture.client_dir.clone()),
    ..app::config::ServerOverrides::default()
  })
  .unwrap();
  let database = app::config::database_path(&server_config.database_url).unwrap();
  std::fs::write(&database, b"").unwrap();
  let mut own = command(&fixture.client_dir);
  own
    .env("DOPBASE_PUBLIC_URL", &local_url)
    .args(["connect", &local_url]);
  let mut terminal = Terminal::new(own);
  terminal.reply("Continue?", "n\r");
  assert_eq!(terminal.finish().code(), Some(130));
  assert_eq!(std::fs::read(&config_path).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_local_fails_when_tls_fails_instead_of_calling_it_stopped() {
  use super::support::{Fixture, command, failure, output, serve};
  let fixture = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let before = std::fs::read(&config_path).unwrap();
  // Something accepts the connection but can't do TLS, so the handshake
  // fails. A server is there; it is not stopped.
  let (plain_url, _task) = serve(axum::Router::new()).await;
  let https_url = plain_url.replacen("http://", "https://", 1);

  let mut connect = command(&fixture.client_dir);
  connect
    .env("DOPBASE_PUBLIC_URL", &https_url)
    .args(["connect", "local"]);
  let result = output(connect, None).await;
  failure(
    &result,
    &format!("Could not connect to Dopbase at {https_url}"),
  );
  assert!(
    !String::from_utf8_lossy(&result.stdout).contains("No server is running"),
    "{}",
    String::from_utf8_lossy(&result.stdout)
  );
  assert_eq!(std::fs::read(&config_path).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_local_refuses_a_non_dopbase_answer() {
  use super::support::{Fixture, command, failure, output, serve};
  let fixture = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let before = std::fs::read(&config_path).unwrap();
  let (other_url, _task) = serve(axum::Router::new().route(
    "/api/v1/health",
    axum::routing::get(|| async {
      axum::Json(serde_json::json!({"success": true, "data": {"product": "something-else"}}))
    }),
  ))
  .await;

  let mut connect = command(&fixture.client_dir);
  connect
    .env("DOPBASE_PUBLIC_URL", &other_url)
    .args(["connect", "local"]);
  failure(
    &output(connect, None).await,
    "the server is not a compatible Dopbase v1 server",
  );
  assert_eq!(std::fs::read(&config_path).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_refuses_to_leave_the_local_foreground_server() {
  use super::support::{Fixture, command, failure, output};
  let fixture = Fixture::new().await;
  let destination = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let mut config = app::cli::local_config::read(&config_path).unwrap();
  config.server = Some(fixture.url.clone());
  app::cli::local_config::write(&config_path, &config).unwrap();
  let before = std::fs::read(&config_path).unwrap();
  let _lock = hold_foreground_lock(&fixture.client_dir);

  // The local server's public URL is the current server, so this is a switch
  // away from a foreground server the CLI cannot stop.
  let mut connect = command(&fixture.client_dir);
  connect
    .env("DOPBASE_PUBLIC_URL", &fixture.url)
    .args(["connect", &destination.url]);
  failure(
    &output(connect, None).await,
    &format!("{} is a Dopbase server running from", fixture.url),
  );
  assert_eq!(std::fs::read(&config_path).unwrap(), before);
}

/// With nothing saved the CLI already talks to this machine's server at the
/// default URL. `local` then means "stay here", even when the public URL is
/// a different address for the same server.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn connect_local_stays_put_when_the_default_already_reaches_it() {
  use super::support::{Fixture, command, output};
  let fixture = Fixture::new().await;
  let config_path = fixture.client_dir.join("dopbase.toml");
  let _ = std::fs::remove_file(&config_path);
  let session = fixture.login_file();
  assert!(session.exists());

  let mut connect = command(&fixture.client_dir);
  connect
    .env("DOPBASE_PUBLIC_URL", "https://dopbase.internal")
    .args(["connect", "local"]);
  let result = output(connect, None).await;
  let stdout = String::from_utf8_lossy(&result.stdout);
  assert!(
    result.status.success(),
    "{stdout}{}",
    String::from_utf8_lossy(&result.stderr)
  );
  assert!(
    stdout.contains("Already connected to http://localhost:8840"),
    "{stdout}"
  );
  assert!(session.exists(), "the CLI session was kept");
  let config = app::cli::local_config::read(&config_path).unwrap();
  assert_eq!(config.server, None);
}

/// What `dopbase status` prints for a client directory pointed at
/// `url`, with `token` saved as its session and `environment_token` in
/// `DOPBASE_TOKEN`.
async fn human_status(
  url: &str,
  token: Option<&str>,
  environment_token: Option<&str>,
) -> String {
  use super::support::{command, output};
  let directory = TempDir::new().unwrap();
  let resolved = ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  if let Some(token) = token {
    app::cli::session::save(&resolved, token, None).unwrap();
  }
  let mut status = command(directory.path());
  status.args(["--server", url, "status"]);
  if let Some(token) = environment_token {
    status.env("DOPBASE_TOKEN", token);
  }
  let result = output(status, None).await;
  assert!(result.status.success(), "{result:?}");
  String::from_utf8(result.stdout).unwrap()
}

use super::support::field;

/// An address nothing listens on.
fn closed_url() -> String {
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  format!("http://{}", listener.local_addr().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_of_an_offline_server_cannot_name_the_role() {
  let stdout = human_status(&closed_url(), Some("dbc_saved-session"), None).await;
  assert_eq!(field(&stdout, "Server status:"), "offline (cache)");
  assert_eq!(field(&stdout, "Role:"), "unknown (server offline)");
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_of_a_saved_login_without_an_email_asks_to_log_in_again() {
  let stdout = human_status(&closed_url(), Some("dbc_saved-session"), None).await;
  assert_eq!(
    field(&stdout, "Email:"),
    "unknown (run dopbase login again to refresh)"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_names_saved_tokens_by_their_kind() {
  for (token, expected) in [
    (
      "dbs_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
      "runner token (saved)",
    ),
    ("dpp_saved-personal-token", "personal token (saved)"),
  ] {
    let stdout = human_status(&closed_url(), Some(token), None).await;
    assert_eq!(field(&stdout, "Authentication:"), expected);
    assert!(!stdout.contains(token), "{stdout}");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_of_a_personal_token_shows_the_account_behind_it() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  fixture.sign_in_member().await;
  let created = fixture
    .json(&["token", "personal", "create", "--name", "laptop"])
    .await;
  let token = created["plaintextToken"].as_str().unwrap();

  let stdout = human_status(&fixture.url, None, Some(token)).await;
  assert_eq!(
    field(&stdout, "Authentication:"),
    "personal token (DOPBASE_TOKEN)"
  );
  assert_eq!(field(&stdout, "Email:"), "member@dopbase.com");
  assert_eq!(
    field(&stdout, "Role:"),
    "Member (the token may reach less, run dopbase access)"
  );
  assert!(!stdout.contains("Owner:"), "{stdout}");
  fixture.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_flags_an_unrecognized_environment_token() {
  let stdout = human_status(&closed_url(), None, Some("other-secret")).await;
  assert_eq!(
    field(&stdout, "Authentication:"),
    "unrecognized token (DOPBASE_TOKEN)"
  );
  assert!(!stdout.contains("other-secret"), "{stdout}");
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_without_credentials_says_how_to_sign_in() {
  let stdout = human_status(&closed_url(), None, None).await;
  assert_eq!(
    field(&stdout, "Authentication:"),
    "none (run dopbase login)"
  );
  assert_eq!(field(&stdout, "Role:"), "none");
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_of_an_expired_session_asks_to_log_in_again() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let stdout = human_status(&fixture.url, Some("dbc_not-a-real-session"), None).await;
  assert_eq!(field(&stdout, "Server status:"), "connected (live)");
  assert_eq!(field(&stdout, "Role:"), "unknown (run dopbase login again)");
  fixture.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn human_status_names_the_default_environment() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "default", &id]).await;
  let result = fixture.run(&["status"]).await;
  assert!(result.status.success(), "{result:?}");
  let stdout = String::from_utf8(result.stdout).unwrap();
  // The default is saved by name, so the line reads the way you'd type it,
  // and the project in it needs no line of its own.
  assert_eq!(field(&stdout, "Environment:"), "fixture/local");
  assert!(!stdout.contains("Project:"), "{stdout}");
  fixture.stop().await;
}

/// The old `client` forms and the command that replaced each one. `None`
/// is the bare group, which has no single replacement.
const OLD_CLIENT_FORMS: [(&[&str], Option<&str>); 4] = [
  (&["client"], None),
  (&["client", "connect"], Some("dopbase connect")),
  (
    &["client", "connect", "https://example.dopbase.dev"],
    Some("dopbase connect"),
  ),
  (&["client", "status"], Some("dopbase status")),
];

#[tokio::test(flavor = "multi_thread")]
async fn old_client_commands_name_their_replacement_and_change_nothing() {
  use super::support::{command, output};
  let directory = TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  for (arguments, replacement) in OLD_CLIENT_FORMS {
    let mut old = command(&data_dir);
    old.args(arguments);
    let result = output(old, None).await;
    assert_eq!(result.status.code(), Some(1), "{arguments:?}");
    assert!(result.stdout.is_empty(), "{arguments:?}");
    let notice = String::from_utf8(result.stderr).unwrap();
    assert!(notice.starts_with("Info:"), "{arguments:?}: {notice}");
    let named = replacement.unwrap_or("dopbase connect <SERVER>");
    assert!(notice.contains(named), "{arguments:?}: {notice}");
    assert!(!data_dir.exists(), "{arguments:?} wrote state");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn old_client_commands_report_their_replacement_as_json() {
  use super::support::{command, output};
  let directory = TempDir::new().unwrap();
  for (arguments, replacement) in OLD_CLIENT_FORMS {
    let mut old = command(directory.path());
    old.arg("--json").args(arguments);
    let result = output(old, None).await;
    assert_eq!(result.status.code(), Some(1), "{arguments:?}");
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["success"], false, "{arguments:?}");
    match replacement {
      Some(replacement) => {
        assert_eq!(value["info"]["code"], "COMMAND_REPLACED", "{arguments:?}");
        assert_eq!(value["info"]["replacement"], replacement, "{arguments:?}");
      }
      None => {
        assert_eq!(value["info"]["code"], "COMMAND_REMOVED");
        assert!(value["info"].get("replacement").is_none());
      }
    }
  }
}
