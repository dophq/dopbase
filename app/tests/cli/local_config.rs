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
  }
}

#[test]
fn default_environment_is_saved_for_the_saved_server() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://one.example.com");

  assert!(!save_default_environment(&server, "env_01TEST").unwrap());
  let contents = std::fs::read_to_string(&server.config_path).unwrap();
  assert!(contents.starts_with("# Dopbase client configuration\n"));
  assert!(contents.contains("# Saved client settings\n"));
  assert_eq!(
    read(&server.config_path).unwrap(),
    ClientConfig {
      server: Some("https://one.example.com".into()),
      environment: Some("env_01TEST".into()),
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

  assert!(save_default_environment(&server, "env_01TEST").unwrap());
  let saved = read(&server.config_path).unwrap();
  assert_eq!(saved.server.as_deref(), Some("https://two.example.com"));
  assert_eq!(saved.environment.as_deref(), Some("env_01TEST"));
}

#[test]
fn resolved_default_must_match_the_active_server() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "https://one.example.com");
  server.config.environment = Some("env_01TEST".into());
  assert_eq!(server.default_environment(), Some("env_01TEST"));

  server.url = "https://two.example.com".into();
  assert_eq!(server.default_environment(), None);
}

#[test]
fn a_default_without_a_saved_server_belongs_to_the_localhost_default() {
  let directory = TempDir::new().unwrap();
  let mut server = server(&directory, "http://localhost:8840");
  server.config = ClientConfig {
    environment: Some("env_01TEST".into()),
    ..ClientConfig::default()
  };
  assert_eq!(server.default_environment(), Some("env_01TEST"));

  server.url = "https://one.example.com".into();
  assert_eq!(server.default_environment(), None);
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
