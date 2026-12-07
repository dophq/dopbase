use app::cli::local_config::{
  ClientConfig, ResolvedServer, ServerSource, clear_default_environment, migrate_legacy, normalize,
  normalize_connect_target, read, save_default_environment,
};
use tempfile::TempDir;

fn server(
  directory: &TempDir,
  url: &str,
) -> ResolvedServer {
  ResolvedServer {
    url: url.into(),
    source: ServerSource::Config,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig {
      server: Some(url.into()),
      ..ClientConfig::default()
    },
    project_file: None,
  }
}

fn default_reference(server: &ResolvedServer) -> Option<String> {
  server
    .default_environment()
    .map(|selection| selection.reference)
}

#[test]
fn default_environment_is_saved_for_the_saved_server() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://one.example.com");

  assert!(!save_default_environment(&server, "billing", "staging").unwrap());
  let contents = std::fs::read_to_string(&server.config_path).unwrap();
  assert!(contents.starts_with("# Dopbase client configuration\n"));
  assert!(contents.contains("# Saved client settings\n"));
  assert_eq!(
    read(&server.config_path).unwrap(),
    ClientConfig {
      server: Some("https://one.example.com".into()),
      project: Some("billing".into()),
      environment: Some("staging".into()),
      ..ClientConfig::default()
    }
  );
}

#[test]
fn a_default_for_a_server_from_a_flag_saves_that_server_too() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "https://one.example.com");
  server.url = "https://two.example.com".into();
  server.source = ServerSource::Argument;

  assert!(save_default_environment(&server, "billing", "staging").unwrap());
  let saved = read(&server.config_path).unwrap();
  assert_eq!(saved.server.as_deref(), Some("https://two.example.com"));
  assert_eq!(saved.environment.as_deref(), Some("staging"));
}

#[test]
fn resolved_default_must_match_the_active_server() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "https://one.example.com");
  server.config.environment = Some("env_01TEST".into());
  assert_eq!(default_reference(&server).as_deref(), Some("env_01TEST"));

  server.url = "https://two.example.com".into();
  assert_eq!(default_reference(&server), None);
}

#[test]
fn a_default_without_a_saved_server_belongs_to_the_localhost_default() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "http://localhost:8840");
  server.config = ClientConfig {
    environment: Some("env_01TEST".into()),
    ..ClientConfig::default()
  };
  assert_eq!(default_reference(&server).as_deref(), Some("env_01TEST"));

  server.url = "https://one.example.com".into();
  assert_eq!(default_reference(&server), None);
}

#[test]
fn clearing_only_removes_the_active_servers_default() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "https://one.example.com");
  server.config.environment = Some("env_01TEST".into());
  app::cli::local_config::write(&server.config_path, &server.config).unwrap();

  let other = ResolvedServer {
    url: "https://two.example.com".into(),
    source: ServerSource::Argument,
    config_path: server.config_path.clone(),
    config: server.config.clone(),
    project_file: None,
  };
  assert!(!clear_default_environment(&other).unwrap());
  assert!(read(&server.config_path).unwrap().environment.is_some());

  assert!(clear_default_environment(&server).unwrap());
  let contents = std::fs::read_to_string(&server.config_path).unwrap();
  assert_eq!(
    contents.matches("# Dopbase client configuration").count(),
    1
  );
  assert_eq!(contents.matches("# Saved client settings").count(), 1);
  assert!(read(&server.config_path).unwrap().environment.is_none());
}

#[test]
fn an_old_key_in_dopbase_toml_is_refused_by_name() {
  let directory = TempDir::new().unwrap();
  let path = directory.path().join("dopbase.toml");
  std::fs::write(&path, "server_url = 'https://one.example.com'\n").unwrap();

  let error = format!("{:#}", read(&path).unwrap_err());
  assert!(error.contains("unknown field `server_url`"), "{error}");
}

/// Writes an old `config.toml` next to the `dopbase.toml` it migrates to.
fn legacy(
  directory: &TempDir,
  contents: &str,
) -> std::path::PathBuf {
  std::fs::write(directory.path().join("config.toml"), contents).unwrap();
  directory.path().join("dopbase.toml")
}

#[test]
fn an_old_config_moves_to_dopbase_toml_with_its_default() {
  let directory = TempDir::new().unwrap();
  let path = legacy(
    &directory,
    "version = 1\nserver_url = 'https://one.example.com'\n\n[default_environment]\nserver_url = 'https://one.example.com'\nenvironment_id = 'env_01TEST'\n",
  );

  let migration = migrate_legacy(&path).unwrap().unwrap();
  assert_eq!(
    read(&path).unwrap(),
    ClientConfig {
      server: Some("https://one.example.com".into()),
      environment: Some("env_01TEST".into()),
      ..ClientConfig::default()
    }
  );
  assert!(!directory.path().join("config.toml").exists());
  assert!(!migration.to_string().contains("Dropped"), "{migration}");
}

#[test]
fn an_old_default_for_the_localhost_default_moves_without_a_server() {
  let directory = TempDir::new().unwrap();
  let path = legacy(
    &directory,
    "version = 1\n[default_environment]\nserver_url = 'http://localhost:8840/'\nenvironment_id = 'env_01TEST'\n",
  );

  migrate_legacy(&path).unwrap().unwrap();
  let config = read(&path).unwrap();
  assert_eq!(config.server, None);
  assert_eq!(config.environment.as_deref(), Some("env_01TEST"));
}

#[test]
fn an_old_default_for_another_server_is_dropped_and_named() {
  let directory = TempDir::new().unwrap();
  let path = legacy(
    &directory,
    "version = 1\nserver_url = 'https://one.example.com'\n[default_environment]\nserver_url = 'https://two.example.com'\nenvironment_id = 'env_02TEST'\n",
  );

  let migration = migrate_legacy(&path).unwrap().unwrap();
  assert_eq!(read(&path).unwrap().environment, None);
  let notice = migration.to_string();
  assert!(
    notice.contains("Dropped default environment env_02TEST saved for https://two.example.com"),
    "{notice}"
  );
}

#[test]
fn an_old_config_with_only_examples_is_replaced_by_the_new_reference() {
  let directory = TempDir::new().unwrap();
  let path = legacy(
    &directory,
    "# Dopbase client configuration\n# server_url = 'x'\n",
  );

  migrate_legacy(&path).unwrap().unwrap();
  let text = std::fs::read_to_string(&path).unwrap();
  assert!(toml::from_str::<toml::Table>(&text).unwrap().is_empty());
  assert!(text.contains("# server = "), "{text}");
  assert!(!directory.path().join("config.toml").exists());
}

#[test]
fn migration_stops_when_both_files_hold_settings() {
  let directory = TempDir::new().unwrap();
  let path = legacy(
    &directory,
    "version = 1\nserver_url = 'https://one.example.com'\n",
  );
  std::fs::write(&path, "server = 'https://two.example.com'\n").unwrap();

  let error = migrate_legacy(&path).unwrap_err().to_string();
  assert!(error.starts_with("Both "), "{error}");
  assert_eq!(
    read(&path).unwrap().server.as_deref(),
    Some("https://two.example.com")
  );
  assert!(directory.path().join("config.toml").exists());
}

#[test]
fn an_old_config_with_only_examples_is_deleted_beside_saved_settings() {
  let directory = TempDir::new().unwrap();
  let path = legacy(
    &directory,
    "# Dopbase client configuration\n# server_url = 'x'\n",
  );
  std::fs::write(&path, "server = 'https://two.example.com'\n").unwrap();

  migrate_legacy(&path).unwrap().unwrap();
  assert_eq!(
    std::fs::read_to_string(&path).unwrap(),
    "server = 'https://two.example.com'\n"
  );
  assert!(!directory.path().join("config.toml").exists());
}

#[test]
fn nothing_moves_without_an_old_config() {
  let directory = TempDir::new().unwrap();
  let path = directory.path().join("dopbase.toml");

  assert!(migrate_legacy(&path).unwrap().is_none());
  assert!(!path.exists());
}

#[test]
fn explicit_server_urls_accept_http_and_https() {
  for url in [
    "https://dopbase.example.com",
    "http://dopbase.example.com",
    "http://localhost:8840",
    "http://127.0.0.42:8840",
    "http://[::1]:8840",
    "http://192.168.1.10:8840",
    "http://[2001:db8::1]:8840",
  ] {
    assert!(normalize(url).is_ok(), "expected {url} to be accepted");
  }
}

#[test]
fn bare_ip_addresses_default_to_http() {
  assert_eq!(
    normalize_connect_target("192.168.1.20").unwrap(),
    "http://192.168.1.20"
  );
  assert_eq!(
    normalize_connect_target("192.168.1.20:8840").unwrap(),
    "http://192.168.1.20:8840"
  );
  assert_eq!(
    normalize_connect_target("2001:db8::1").unwrap(),
    "http://[2001:db8::1]"
  );
  assert_eq!(
    normalize_connect_target("[2001:db8::1]:8840").unwrap(),
    "http://[2001:db8::1]:8840"
  );
}

#[test]
fn bare_domains_require_an_explicit_scheme() {
  assert_eq!(
    normalize_connect_target("dopbase.example.com")
      .unwrap_err()
      .to_string(),
    "Server domains must include http:// or https://. For example: https://dopbase.example.com"
  );
}

#[test]
fn invalid_server_input_explains_the_accepted_formats() {
  let error = normalize_connect_target("sdkfsdf").unwrap_err().to_string();
  assert!(error.contains("is not valid"), "{error}");
  assert!(error.contains("https://dopbase.example.com"), "{error}");
  assert!(error.contains("192.168.1.20:8840"), "{error}");

  for value in [
    " http://dopbase.example.com",
    "http://sdkfsdf",
    "192.168.1.999",
  ] {
    assert!(
      normalize_connect_target(value)
        .unwrap_err()
        .to_string()
        .contains("is not valid"),
      "{value}"
    );
  }
}

#[test]
fn invalid_server_ports_have_a_focused_error() {
  for value in [
    "192.168.1.20:0",
    "192.168.1.20:65536",
    "https://dopbase.example.com:0",
    "https://dopbase.example.com:65536",
  ] {
    assert_eq!(
      normalize_connect_target(value).unwrap_err().to_string(),
      "The server port must be between 1 and 65535. For example: 192.168.1.20:8840",
      "{value}"
    );
  }
}

#[test]
fn unsupported_schemes_and_url_metadata_are_rejected() {
  assert_eq!(
    normalize_connect_target("ftp://dopbase.example.com")
      .unwrap_err()
      .to_string(),
    "The server address must use http:// or https://. For example: https://dopbase.example.com"
  );

  assert!(
    normalize_connect_target("https://user:pass@dopbase.example.com")
      .unwrap_err()
      .to_string()
      .contains("must not contain credentials")
  );
  // A rejected address is echoed, often into CI logs, without its password.
  for value in [
    "https://ci:hunter2@intranet",
    " https://ci:hunter2@dopbase.example.com",
    "https://ci:hunter2@exa mple.com",
    "ci:hunter2@sdkfsdf",
    " https://ci:hun/ter2@dopbase.example.com",
    "https://ci:hunter2@dopbase.example.com\n",
    "https://ci:12/hunter2@intranet",
    " ci:hunter2@host/a://b",
  ] {
    let error = normalize_connect_target(value).unwrap_err().to_string();
    assert!(!error.contains("hunter2"), "{value}: {error}");
  }
  assert!(
    normalize_connect_target("https://dopbase.example.com?mode=test")
      .unwrap_err()
      .to_string()
      .contains("must not contain a query or fragment")
  );
}

#[test]
fn commented_client_examples_parse_without_selecting_an_example_environment() {
  let directory = TempDir::new().unwrap();
  let path = directory.path().join("dopbase.toml");
  app::cli::local_config::write(&path, &ClientConfig::default()).unwrap();
  let text = std::fs::read_to_string(&path).unwrap();
  let examples = text.split("# Saved client settings").next().unwrap();
  assert!(toml::from_str::<toml::Table>(examples).unwrap().is_empty());
  let uncommented = examples
    .lines()
    .filter_map(|line| line.strip_prefix("# "))
    .filter(|line| {
      line.starts_with("version = ")
        || line.starts_with("server = ")
        || line.starts_with("environment = ")
    })
    .collect::<Vec<_>>()
    .join("\n");
  let example: ClientConfig = toml::from_str(&uncommented).unwrap();
  assert_eq!(
    example,
    ClientConfig {
      server: Some("http://localhost:8840".into()),
      environment: Some("env_482731".into()),
      ..ClientConfig::default()
    }
  );
  assert!(read(&path).unwrap().environment.is_none());
}

use app::cli::local_config::{EnvironmentOrigin, EnvironmentSelection, select_environment};
use std::env::VarError;

fn global_default() -> Option<EnvironmentSelection> {
  Some(EnvironmentSelection {
    reference: "env_default".into(),
    origin: EnvironmentOrigin::GlobalFile("/home/dopbase.toml".into()),
  })
}

#[test]
fn an_environment_comes_from_the_argument_then_the_variable_then_the_default() {
  let chosen = |argument: Option<&str>, variable| {
    select_environment(argument.map(str::to_owned), variable, global_default()).unwrap()
  };
  assert_eq!(
    chosen(Some("env_explicit"), Ok("env_variable".into())),
    EnvironmentSelection {
      reference: "env_explicit".into(),
      origin: EnvironmentOrigin::Argument,
    }
  );
  assert_eq!(
    chosen(None, Ok("env_variable".into())),
    EnvironmentSelection {
      reference: "env_variable".into(),
      origin: EnvironmentOrigin::Variable,
    }
  );
  assert_eq!(
    chosen(None, Err(VarError::NotPresent)),
    global_default().unwrap()
  );
}

#[test]
fn an_empty_environment_variable_is_refused() {
  let error = select_environment(None, Ok(String::new()), global_default())
    .unwrap_err()
    .to_string();
  assert_eq!(error, "DOPBASE_ENV is set but empty");
}

#[test]
fn no_environment_anywhere_says_how_to_set_one() {
  let message = select_environment(None, Err(VarError::NotPresent), None)
    .unwrap_err()
    .to_string();
  assert!(message.contains("dopbase.json"), "{message}");
  assert!(
    message.contains("dopbase env default <ENVIRONMENT_REF>"),
    "{message}"
  );
}

#[test]
fn a_non_unicode_environment_variable_is_refused() {
  let error = select_environment(
    None,
    Err(VarError::NotUnicode("invalid".into())),
    global_default(),
  )
  .unwrap_err()
  .to_string();
  assert_eq!(error, "DOPBASE_ENV contains invalid Unicode");
}

/// A data directory with a global `dopbase.toml`, and a checkout beside it.
struct Layout {
  _directory: TempDir,
  data: std::path::PathBuf,
  repo: std::path::PathBuf,
}

impl Layout {
  fn new(global: &str) -> Self {
    let directory = TempDir::new().unwrap();
    let data = directory.path().join("data");
    let repo = directory.path().join("repo");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(data.join("dopbase.toml"), global).unwrap();
    Self {
      _directory: directory,
      data,
      repo,
    }
  }

  fn project_file(
    &self,
    name: &str,
    text: &str,
  ) -> std::path::PathBuf {
    let path = self.repo.join(name);
    std::fs::write(&path, text).unwrap();
    // The path the CLI reports, with symlinks such as macOS's /var resolved.
    app::cli::project_config::canonical(&path)
  }

  /// `client status --json` run in the checkout. Nothing listens on the
  /// servers these tests name, so status reports them offline.
  fn status(
    &self,
    arguments: &[&str],
  ) -> std::process::Output {
    let mut command = crate::commands::support::command(&self.data);
    command
      .current_dir(&self.repo)
      .args(arguments)
      .args(["--json", "client", "status"]);
    command.output().unwrap()
  }

  fn status_json(
    &self,
    arguments: &[&str],
  ) -> serde_json::Value {
    crate::commands::support::success(&self.status(arguments))
  }
}

/// Nothing answers here, so status doesn't wait.
const PROJECT_SERVER: &str = "http://127.0.0.1:9";
const GLOBAL_SERVER: &str = "http://127.0.0.1:7";

#[test]
fn a_project_file_picks_the_server_over_the_global_file() {
  let layout = Layout::new(&format!("server = '{GLOBAL_SERVER}'\n"));
  layout.project_file(
    "dopbase.json",
    &format!(r#"{{"server":"{PROJECT_SERVER}"}}"#),
  );

  let status = layout.status_json(&[]);
  assert_eq!(status["server"], PROJECT_SERVER);
  assert_eq!(status["server_source"], "project");
  assert_eq!(status["global_server"], GLOBAL_SERVER);
}

#[test]
fn the_server_flag_beats_the_project_file() {
  let layout = Layout::new("");
  layout.project_file(
    "dopbase.json",
    &format!(r#"{{"server":"{PROJECT_SERVER}"}}"#),
  );

  let status = layout.status_json(&["--server", GLOBAL_SERVER]);
  assert_eq!(status["server"], GLOBAL_SERVER);
  assert_eq!(status["server_source"], "argument");
}

#[test]
fn a_project_file_without_a_server_keeps_the_global_server() {
  let layout = Layout::new(&format!("server = '{GLOBAL_SERVER}'\n"));
  let path = layout.project_file(
    "dopbase.json",
    r#"{"project":"payment-service","environment":"development"}"#,
  );

  let status = layout.status_json(&[]);
  assert_eq!(status["server"], GLOBAL_SERVER);
  assert_eq!(status["server_source"], "config");
  assert_eq!(status["environment"], "payment-service/development");
  assert_eq!(status["environment_source"], path.display().to_string());
}

#[test]
fn the_project_files_environment_beats_the_global_one() {
  let layout = Layout::new(&format!(
    "server = '{GLOBAL_SERVER}'\nproject = 'billing'\nenvironment = 'staging'\n"
  ));
  layout.project_file(
    "dopbase.json",
    r#"{"project":"payment-service","environment":"development"}"#,
  );

  let status = layout.status_json(&[]);
  assert_eq!(status["project"], "payment-service");
  assert_eq!(status["environment"], "payment-service/development");
}

#[test]
fn the_global_environment_is_ignored_while_a_project_file_picks_another_server() {
  let layout = Layout::new(&format!(
    "server = '{GLOBAL_SERVER}'\nproject = 'billing'\nenvironment = 'staging'\n"
  ));
  layout.project_file(
    "dopbase.json",
    &format!(r#"{{"server":"{PROJECT_SERVER}"}}"#),
  );

  let status = layout.status_json(&[]);
  assert_eq!(status["environment"], serde_json::Value::Null);
  assert_eq!(status["project"], serde_json::Value::Null);
}

#[test]
fn the_branch_entry_beats_the_project_environment() {
  let layout = Layout::new("");
  layout.project_file(
    "dopbase.toml",
    "project = 'payment-service'\nenvironment = 'development'\n\n[branches]\nstaging = 'staging'\n",
  );
  std::fs::create_dir_all(layout.repo.join(".git")).unwrap();
  std::fs::write(
    layout.repo.join(".git/HEAD"),
    "ref: refs/heads/release/staging\n",
  )
  .unwrap();

  let status = layout.status_json(&[]);
  assert_eq!(status["environment"], "payment-service/staging");
  assert_eq!(status["environment_source"], "branch release/staging");
}

#[test]
fn an_invalid_server_in_a_project_file_names_the_file() {
  let layout = Layout::new("");
  let path = layout.project_file("dopbase.json", r#"{"server":"not a url"}"#);

  let output = layout.status(&[]);
  assert!(!output.status.success());
  // Parsed, not searched as text: JSON escapes each `\` in a Windows path.
  let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
  assert_eq!(
    error["error"]["CLI_ERROR"],
    format!("invalid server in {}", path.display())
  );
}

#[test]
fn a_json_file_beside_a_toml_file_is_named_in_a_warning() {
  let layout = Layout::new("");
  let toml = layout.project_file("dopbase.toml", "project = 'payment-service'\n");
  let json = layout.project_file("dopbase.json", r#"{"project":"ignored"}"#);

  let output = layout.status(&[]);
  let status = crate::commands::support::success(&output);
  assert_eq!(status["project"], "payment-service");
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains(&format!(
      "ignoring {} because {} is in the same folder",
      json.display(),
      toml.display()
    )),
    "{stderr}"
  );
}

#[test]
fn a_bare_name_is_qualified_with_the_project() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "https://one.example.com");
  server.config.project = Some("billing".into());

  assert_eq!(server.qualify("staging"), "billing/staging");
  assert_eq!(server.qualify("other/staging"), "other/staging");
  assert_eq!(server.qualify("env_01TEST"), "env_01TEST");
}
