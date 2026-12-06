use std::fs;
use std::net::SocketAddr;

use app::config::{
  EnvironmentOverrides, PublicUrlSource, ServerConfig, ServerOverrides,
  resolve_implicit_public_url, sqlite_url,
};
use app::constants::config::{
  DATABASE_FILENAME, DEFAULT_BIND_ADDRESS, MASTER_KEY_FILENAME, SERVER_CONFIG_FILENAME,
};
use app::services::features::{Feature, Features};

#[test]
fn defaults_use_the_dopbase_data_directory() {
  let config = ServerConfig::default();
  assert_eq!(
    config.database_url,
    sqlite_url(&config.data_dir.join(DATABASE_FILENAME))
  );
  assert_eq!(
    config.master_key.path,
    config.data_dir.join(MASTER_KEY_FILENAME)
  );
  assert_eq!(
    config.config_path,
    config.data_dir.join(SERVER_CONFIG_FILENAME)
  );
  assert!(config.web_ui_enabled);
  config.validate().unwrap();
}

#[test]
fn cli_overrides_environment_and_config_file() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config_path = data_dir.join(SERVER_CONFIG_FILENAME);
  fs::write(
    &config_path,
    "host = '127.0.0.1'\nport = 1001\n[master_key]\npath = 'file.key'\n",
  )
  .unwrap();
  let overrides = ServerOverrides {
    data_dir: Some(data_dir.clone()),
    port: Some(3003),
    master_key_path: Some(directory.path().join("cli.key")),
    ..Default::default()
  };
  let environment = EnvironmentOverrides {
    port: Some("2002".into()),
    master_key_path: Some(directory.path().join("environment.key")),
    ..Default::default()
  };

  let config = ServerConfig::load_with_environment(&overrides, environment).unwrap();
  assert_eq!(config.data_dir, data_dir);
  assert_eq!(config.bind_address, "127.0.0.1:3003");
  assert_eq!(
    config.database_url,
    sqlite_url(&data_dir.join(DATABASE_FILENAME))
  );
  assert_eq!(config.master_key.path, directory.path().join("cli.key"));
}

#[test]
fn docs_precedence_is_config_then_environment_then_cli() {
  // Default: docs are disabled.
  assert!(!ServerConfig::default().docs_enabled);

  struct Case {
    config_file: Option<&'static str>,
    environment: EnvironmentOverrides,
    cli: Option<bool>,
    expected: bool,
  }

  let cases = [
    Case {
      config_file: None,
      environment: EnvironmentOverrides::default(),
      cli: None,
      expected: false,
    },
    Case {
      config_file: Some("docs = true\n"),
      environment: EnvironmentOverrides::default(),
      cli: None,
      expected: true,
    },
    Case {
      config_file: None,
      environment: EnvironmentOverrides {
        docs: Some("true".into()),
        ..Default::default()
      },
      cli: None,
      expected: true,
    },
    Case {
      config_file: Some("docs = true\n"),
      environment: EnvironmentOverrides {
        docs: Some("true".into()),
        ..Default::default()
      },
      cli: Some(false),
      expected: false,
    },
  ];

  for case in cases {
    let directory = tempfile::TempDir::new().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    if let Some(contents) = case.config_file {
      fs::write(data_dir.join(SERVER_CONFIG_FILENAME), contents).unwrap();
    }
    let config = ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(data_dir),
        docs: case.cli,
        ..Default::default()
      },
      case.environment,
    )
    .unwrap();
    assert_eq!(config.docs_enabled, case.expected);
  }

  // An unparseable environment value is rejected.
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let result = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      ..Default::default()
    },
    EnvironmentOverrides {
      docs: Some("yes".into()),
      ..Default::default()
    },
  );
  assert!(
    result
      .unwrap_err()
      .to_string()
      .contains("invalid DOPBASE_DOCS")
  );
}

#[test]
fn update_check_is_off_unless_the_file_or_environment_turns_it_on() {
  assert!(!ServerConfig::default().update_check);
  let load = |file: Option<&str>, environment: Option<&str>| {
    let directory = tempfile::TempDir::new().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    if let Some(contents) = file {
      fs::write(data_dir.join(SERVER_CONFIG_FILENAME), contents).unwrap();
    }
    ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(data_dir),
        ..Default::default()
      },
      EnvironmentOverrides {
        update_check: environment.map(Into::into),
        ..Default::default()
      },
    )
  };
  assert!(!load(None, None).unwrap().update_check);
  assert!(
    load(Some("update_check = true\n"), None)
      .unwrap()
      .update_check
  );
  assert!(load(None, Some("true")).unwrap().update_check);
  assert!(
    !load(Some("update_check = true\n"), Some("false"))
      .unwrap()
      .update_check
  );
  assert!(
    format!("{:#}", load(None, Some("yes")).unwrap_err()).contains("invalid DOPBASE_UPDATE_CHECK")
  );
}

fn load_error_reporting(environment: Option<&str>) -> anyhow::Result<ServerConfig> {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      ..Default::default()
    },
    EnvironmentOverrides {
      error_reporting: environment.map(Into::into),
      ..Default::default()
    },
  )
}

// The test build has no Sentry projects compiled in, like any build from
// source. `tests/services/error_reporting.rs` covers an official binary.
#[test]
fn a_build_from_source_never_reports_even_when_asked() {
  assert_eq!(load_error_reporting(None).unwrap().error_reporting, None);
  assert_eq!(
    load_error_reporting(Some("true")).unwrap().error_reporting,
    None
  );
}

#[test]
fn an_empty_error_reporting_value_stops_startup() {
  let error = load_error_reporting(Some("")).unwrap_err();
  assert!(
    format!("{error:#}").contains("invalid DOPBASE_ERROR_REPORTING"),
    "{error:#}"
  );
}

#[test]
fn port_override_derives_loopback_public_url() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      port: Some(9000),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.bind_address, "127.0.0.1:9000");
  assert_eq!(config.public_url, "http://localhost:9000");
}

#[test]
fn host_and_port_compose_bind_address() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      host: Some("0.0.0.0".into()),
      port: Some(9000),
      public_url: Some("https://dopbase.example.com".into()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.bind_address, "0.0.0.0:9000");
  assert_eq!(config.public_url, "https://dopbase.example.com");
}

#[test]
fn concrete_network_host_uses_the_server_host_placeholder() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      host: Some("192.168.1.20".into()),
      port: Some(9000),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.public_url, "http://SERVER_HOST:9000");
  assert_eq!(
    config.public_url_source,
    PublicUrlSource::NetworkPlaceholder
  );
  let warning = config.public_url_warning().unwrap();
  assert!(warning.contains("Replace SERVER_HOST"));
  assert!(warning.contains("does not encrypt credentials, secrets, or setup tokens"));
  assert!(warning.contains("DOPBASE_PUBLIC_URL"));
  assert!(warning.contains("server.toml"));
}

#[test]
fn non_loopback_hosts_use_the_server_host_placeholder() {
  for bind in ["0.0.0.0:8840", "[::]:9000", "192.168.1.20:9100"] {
    let bind: SocketAddr = bind.parse().unwrap();
    let (public_url, source) = resolve_implicit_public_url(bind);
    assert_eq!(public_url, format!("http://SERVER_HOST:{}", bind.port()));
    assert_eq!(source, PublicUrlSource::NetworkPlaceholder);
  }
}

#[test]
fn wildcard_host_loads_without_network_detection() {
  let directory = tempfile::TempDir::new().unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(directory.path().join("data")),
      host: Some("0.0.0.0".into()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.bind_address, "0.0.0.0:8840");
  assert_eq!(config.public_url, "http://SERVER_HOST:8840");
}

#[test]
fn explicit_public_urls_accept_http_and_https() {
  for public_url in [
    "https://dopbase.example.com",
    "https://203.0.113.10:8840",
    "http://dopbase.example.com",
    "http://203.0.113.10:8840",
    "http://localhost:8840",
    "http://127.0.0.9:8840",
    "http://[::1]:8840",
  ] {
    let directory = tempfile::TempDir::new().unwrap();
    let config = ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(directory.path().join("data")),
        public_url: Some(public_url.into()),
        ..Default::default()
      },
      EnvironmentOverrides::default(),
    );
    assert!(config.is_ok(), "expected {public_url} to be accepted");
  }
}

#[test]
fn remote_http_public_urls_have_a_security_warning() {
  for public_url in ["http://dopbase.example.com", "http://10.0.0.8:8840"] {
    let directory = tempfile::TempDir::new().unwrap();
    let config = ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(directory.path().join("data")),
        public_url: Some(public_url.into()),
        ..Default::default()
      },
      EnvironmentOverrides::default(),
    )
    .unwrap();
    let warning = config.public_url_warning().unwrap();
    assert!(warning.contains(public_url), "{warning}");
    assert!(warning.contains("Use HTTPS for deployments"), "{warning}");
  }

  let https = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(tempfile::TempDir::new().unwrap().path().join("data")),
      public_url: Some("https://dopbase.example.com".into()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert!(https.public_url_warning().is_none());

  for public_url in ["http://localhost:8840", "http://[::1]:8840"] {
    let loopback = ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(tempfile::TempDir::new().unwrap().path().join("data")),
        public_url: Some(public_url.into()),
        ..Default::default()
      },
      EnvironmentOverrides::default(),
    )
    .unwrap();
    assert!(loopback.public_url_warning().is_none(), "{public_url}");
  }
}

#[test]
fn localhost_host_maps_to_loopback() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      host: Some("localhost".into()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.bind_address, "127.0.0.1:8840");
  assert_eq!(config.public_url, "http://localhost:8840");
}

#[test]
fn legacy_config_keys_are_ignored() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config_path = data_dir.join(SERVER_CONFIG_FILENAME);
  fs::write(
    &config_path,
    "bind_address = '0.0.0.0:1001'\ndatabase_url = 'sqlite://elsewhere.db'\n",
  )
  .unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir.clone()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.bind_address, DEFAULT_BIND_ADDRESS);
  assert_eq!(
    config.database_url,
    sqlite_url(&data_dir.join(DATABASE_FILENAME))
  );
}

#[test]
fn environment_port_and_host_are_used() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      ..Default::default()
    },
    EnvironmentOverrides {
      port: Some("9100".into()),
      host: Some("127.0.0.1".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(config.bind_address, "127.0.0.1:9100");
  assert_eq!(config.public_url, "http://localhost:9100");
}

#[test]
fn invalid_environment_port_is_rejected() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let result = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      ..Default::default()
    },
    EnvironmentOverrides {
      port: Some("not-a-port".into()),
      ..Default::default()
    },
  );
  assert!(
    result
      .unwrap_err()
      .to_string()
      .contains("invalid DOPBASE_PORT")
  );
}

#[test]
fn a_host_that_is_not_an_ip_address_is_rejected() {
  let directory = tempfile::TempDir::new().unwrap();
  let result = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(directory.path().join("data")),
      host: Some("dopbase.internal".into()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  );

  let error = result.unwrap_err().to_string();
  assert!(
    error.contains("invalid host \"dopbase.internal\""),
    "{error}"
  );
}

#[test]
fn rejects_a_placeholder_source_with_a_loopback_bind() {
  let config = ServerConfig {
    public_url: "http://SERVER_HOST:8840".into(),
    public_url_source: PublicUrlSource::NetworkPlaceholder,
    ..Default::default()
  };
  let error = config.validate().unwrap_err().to_string();
  assert!(error.contains("loopback bind address"), "{error}");
}

#[cfg(unix)]
#[test]
fn creates_owner_only_data_directory() {
  use std::os::unix::fs::PermissionsExt;
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("private");
  app::config::ensure_data_dir(&data_dir).unwrap();
  assert_eq!(
    fs::metadata(data_dir).unwrap().permissions().mode() & 0o777,
    0o700
  );
}

// sqlx decodes `%XX` in a database URL and reads `?` as the start of
// options, so a data directory holding either used to open another file.
#[tokio::test]
async fn database_url_round_trips_a_path_with_url_characters() {
  let directory = tempfile::TempDir::new().unwrap();
  // Windows file names can't hold `?`.
  let unix_only: &[&str] = if cfg!(windows) { &[] } else { &["what?"] };
  for &name in unix_only
    .iter()
    .chain(&["tag#1", "a%20b", "50% off", "plain"])
  {
    let data_dir = directory.path().join(name);
    let database = data_dir.join(DATABASE_FILENAME);
    let url = sqlite_url(&database);
    assert_eq!(
      app::config::database_path(&url).unwrap(),
      database,
      "{name}"
    );
    let db = app::services::db::DbClient::connect(&url).await.unwrap();
    db.close().await;
    assert!(database.is_file(), "{name}: the database opened elsewhere");
  }
}

fn uncomment_server_examples(reference: &str) -> String {
  reference
    .lines()
    .filter_map(|line| {
      line
        .strip_prefix("# ")
        .or((!line.starts_with('#')).then_some(line))
    })
    .filter(|line| {
      line.starts_with("[master_key]")
        || [
          "version",
          "host",
          "port",
          "public_url",
          "shutdown_grace_seconds",
          "audit_retention_days",
          "secret_history_versions",
          "reauth_interval_minutes",
          "trusted_proxies",
          "docs",
          "web_ui",
          "provider",
          "path",
        ]
        .iter()
        .any(|key| line.starts_with(&format!("{key} = ")))
        || line.starts_with('"')
    })
    .collect::<Vec<_>>()
    .join("\n")
}

#[test]
fn generated_references_load_defaults_and_uncommented_server_examples() {
  let directory = tempfile::TempDir::new().unwrap();
  // Windows file names can't hold `"`, and its paths already hold `\`.
  let name = if cfg!(windows) {
    "data with 'quotes'"
  } else {
    "data with 'quotes' and \\\"slashes"
  };
  let data_dir = directory.path().join(name);
  let overrides = ServerOverrides {
    data_dir: Some(data_dir.clone()),
    port: Some(9000),
    docs: Some(true),
    web_ui: Some(false),
    master_key_path: Some(directory.path().join("temporary.key")),
    ..Default::default()
  };
  let config =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert!(
    !data_dir.exists(),
    "loading configuration must stay read-only"
  );
  config.ensure_reference_files().unwrap();

  for filename in [
    SERVER_CONFIG_FILENAME,
    app::constants::config::CLIENT_CONFIG_FILENAME,
  ] {
    let contents = fs::read_to_string(data_dir.join(filename)).unwrap();
    // Everything is a commented example: new instances run on the defaults.
    let active = toml::from_str::<toml::Table>(&contents).unwrap();
    assert!(active.is_empty(), "{filename}: {active:?}");
  }
  let client = app::cli::local_config::read(&data_dir.join("dopbase.toml")).unwrap();
  assert_eq!(client, app::cli::local_config::ClientConfig::default());

  let reference = fs::read_to_string(&config.config_path).unwrap();
  assert!(!reference.contains("temporary.key"));
  fs::write(&config.config_path, uncomment_server_examples(&reference)).unwrap();
  let reloaded = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir.clone()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(reloaded.bind_address, DEFAULT_BIND_ADDRESS);
  assert_eq!(
    reloaded.public_url,
    app::constants::config::DEFAULT_PUBLIC_URL
  );
  assert_eq!(reloaded.shutdown_grace_seconds, 10);
  assert_eq!(reloaded.audit_retention_days, 365);
  assert_eq!(reloaded.secret_history_versions, 20);
  assert_eq!(reloaded.reauth_interval_minutes, 0);
  assert_eq!(
    reloaded
      .trusted_proxies
      .iter()
      .map(ToString::to_string)
      .collect::<Vec<_>>(),
    ["127.0.0.1/32", "10.0.0.0/8"]
  );
  assert!(!reloaded.docs_enabled);
  assert!(reloaded.web_ui_enabled);
  assert_eq!(reloaded.features, Features::default());
  assert_eq!(reloaded.master_key.provider, "file");
  assert_eq!(reloaded.master_key.path, data_dir.join(MASTER_KEY_FILENAME));
}

#[test]
fn reference_creation_preserves_existing_files_and_custom_config_paths() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  let config_path = directory.path().join("custom/server.toml");
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir.clone()),
      config_path: Some(config_path.clone()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  fs::create_dir_all(&data_dir).unwrap();
  let client_path = data_dir.join("dopbase.toml");
  let saved_client = "# My connection\nversion = 2\nserver = 'https://example.com'\n";
  fs::write(&client_path, saved_client).unwrap();
  config.ensure_reference_files().unwrap();
  assert!(config_path.exists());
  assert!(!data_dir.join(SERVER_CONFIG_FILENAME).exists());
  assert_eq!(fs::read_to_string(&client_path).unwrap(), saved_client);

  let saved_server = "# My server\nport = 9123\ndocs = true\n";
  fs::write(&config_path, saved_server).unwrap();
  config.ensure_reference_files().unwrap();
  assert_eq!(fs::read_to_string(config_path).unwrap(), saved_server);
  assert_eq!(fs::read_to_string(client_path).unwrap(), saved_client);
}

#[test]
fn reference_creation_moves_an_old_client_config() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir.clone()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  fs::create_dir_all(&data_dir).unwrap();
  fs::write(
    data_dir.join("config.toml"),
    "version = 1\nserver_url = 'https://example.com'\n",
  )
  .unwrap();

  config.ensure_reference_files().unwrap();
  let client = app::cli::local_config::read(&data_dir.join("dopbase.toml")).unwrap();
  assert_eq!(client.server.as_deref(), Some("https://example.com"));
  assert!(!data_dir.join("config.toml").exists());
}

#[test]
fn a_client_config_the_server_cannot_move_does_not_stop_it() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir.clone()),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  fs::create_dir_all(&data_dir).unwrap();
  fs::write(
    data_dir.join("config.toml"),
    "version = 1\nserver_url = 'https://one.example.com'\n",
  )
  .unwrap();
  fs::write(
    data_dir.join("dopbase.toml"),
    "server = 'https://two.example.com'\n",
  )
  .unwrap();

  config.ensure_reference_files().unwrap();
  assert!(data_dir.join("config.toml").exists());
  assert!(config.config_path.exists());
}

#[cfg(unix)]
#[test]
fn generated_reference_files_are_private() {
  use std::os::unix::fs::PermissionsExt;
  let directory = tempfile::TempDir::new().unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(directory.path().join("data")),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  config.ensure_reference_files().unwrap();
  for path in [&config.config_path, &config.data_dir.join("dopbase.toml")] {
    assert_eq!(
      fs::metadata(path).unwrap().permissions().mode() & 0o777,
      0o600
    );
  }
}

#[test]
fn web_ui_precedence_is_cli_then_environment_then_file_then_default() {
  for (file, environment, cli, expected) in [
    (None, None, None, true),
    (Some(false), None, None, false),
    (Some(true), None, None, true),
    (Some(true), Some("false"), None, false),
    (Some(false), Some("true"), None, true),
    (Some(true), Some("true"), Some(false), false),
    (Some(false), Some("false"), Some(true), true),
  ] {
    let directory = tempfile::TempDir::new().unwrap();
    if let Some(value) = file {
      fs::write(
        directory.path().join(SERVER_CONFIG_FILENAME),
        format!("web_ui = {value}\n"),
      )
      .unwrap();
    }
    let config = ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(directory.path().into()),
        web_ui: cli,
        ..Default::default()
      },
      EnvironmentOverrides {
        web_ui: environment.map(str::to_owned),
        ..Default::default()
      },
    )
    .unwrap();
    assert_eq!(
      config.web_ui_enabled, expected,
      "file={file:?}, env={environment:?}, cli={cli:?}"
    );
  }
}

#[test]
fn invalid_web_ui_settings_are_rejected() {
  let directory = tempfile::TempDir::new().unwrap();
  let overrides = ServerOverrides {
    data_dir: Some(directory.path().into()),
    ..Default::default()
  };
  for value in ["yes", "0", "", "TRUE"] {
    let error = ServerConfig::load_with_environment(
      &overrides,
      EnvironmentOverrides {
        web_ui: Some(value.into()),
        ..Default::default()
      },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("invalid DOPBASE_WEB_UI"));
  }
  for value in ["'false'", "0"] {
    fs::write(
      directory.path().join(SERVER_CONFIG_FILENAME),
      format!("web_ui = {value}\n"),
    )
    .unwrap();
    let error =
      ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap_err();
    assert!(format!("{error:#}").contains("failed to parse"));
  }
}

#[test]
fn audit_retention_days_reads_from_file_and_environment() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config_path = data_dir.join(SERVER_CONFIG_FILENAME);
  let overrides = ServerOverrides {
    data_dir: Some(data_dir.clone()),
    ..Default::default()
  };

  // Unset keeps a year, including on the first start before server.toml
  // exists and for a server.toml from before retention had a default.
  assert_eq!(ServerConfig::default().audit_retention_days, 365);
  let first_start =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert_eq!(first_start.audit_retention_days, 365);
  assert!(first_start.audit_retention().is_some());
  fs::write(&config_path, "# My server\n").unwrap();
  let without_line =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert_eq!(without_line.audit_retention_days, 365);

  fs::write(&config_path, "audit_retention_days = 90\n").unwrap();
  let from_file =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert_eq!(from_file.audit_retention_days, 90);

  // The environment variable wins over the file.
  let from_environment = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      audit_retention_days: Some("30".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(from_environment.audit_retention_days, 30);

  // 0 keeps the whole log: no retention policy runs.
  fs::write(&config_path, "audit_retention_days = 0\n").unwrap();
  let forever =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert_eq!(forever.audit_retention_days, 0);
  assert!(forever.audit_retention().is_none());
  fs::write(&config_path, "audit_retention_days = 90\n").unwrap();
  let forever = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      audit_retention_days: Some("0".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert!(forever.audit_retention().is_none());
  let error = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      audit_retention_days: Some("soon".into()),
      ..Default::default()
    },
  )
  .unwrap_err();
  assert!(
    format!("{error:#}").contains("invalid DOPBASE_AUDIT_RETENTION_DAYS"),
    "{error}"
  );
}

#[test]
fn secret_history_versions_reads_from_file_and_environment() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config_path = data_dir.join(SERVER_CONFIG_FILENAME);
  let overrides = ServerOverrides {
    data_dir: Some(data_dir.clone()),
    ..Default::default()
  };

  assert_eq!(ServerConfig::default().secret_history_versions, 20);

  fs::write(&config_path, "secret_history_versions = 50\n").unwrap();
  let from_file =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert_eq!(from_file.secret_history_versions, 50);

  // The environment variable wins over the file.
  let from_environment = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      secret_history_versions: Some("5".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(from_environment.secret_history_versions, 5);

  // One retained version would leave nothing to roll back to.
  for value in ["1", "1001"] {
    let error = ServerConfig::load_with_environment(
      &overrides,
      EnvironmentOverrides {
        secret_history_versions: Some(value.into()),
        ..Default::default()
      },
    )
    .unwrap_err();
    assert!(
      format!("{error:#}").contains("secret_history_versions must be between 2 and 1000"),
      "{value}: {error:#}"
    );
  }
  let error = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      secret_history_versions: Some("many".into()),
      ..Default::default()
    },
  )
  .unwrap_err();
  assert!(
    format!("{error:#}").contains("invalid DOPBASE_SECRET_HISTORY_VERSIONS"),
    "{error:#}"
  );
}

#[test]
fn reauth_interval_minutes_defaults_to_off() {
  assert_eq!(ServerConfig::default().reauth_interval_minutes, 0);
  assert_eq!(ServerConfig::default().reauth_interval(), None);
}

#[test]
fn reauth_interval_minutes_reads_from_file() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  fs::write(
    data_dir.join(SERVER_CONFIG_FILENAME),
    "reauth_interval_minutes = 120\n",
  )
  .unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      ..Default::default()
    },
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(config.reauth_interval_minutes, 120);
}

#[test]
fn reauth_interval_minutes_environment_overrides_file() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  fs::write(
    data_dir.join(SERVER_CONFIG_FILENAME),
    "reauth_interval_minutes = 120\n",
  )
  .unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(data_dir),
      ..Default::default()
    },
    EnvironmentOverrides {
      reauth_interval_minutes: Some("30".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(config.reauth_interval_minutes, 30);
}

#[test]
fn reauth_interval_minutes_rejects_out_of_range_values() {
  let directory = tempfile::TempDir::new().unwrap();
  let overrides = ServerOverrides {
    data_dir: Some(directory.path().join("data")),
    ..Default::default()
  };
  let error = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      reauth_interval_minutes: Some("1441".into()),
      ..Default::default()
    },
  )
  .unwrap_err();
  assert!(
    format!("{error:#}")
      .contains("reauth_interval_minutes must be 0 (disabled) or between 1 and 1440"),
    "{error:#}"
  );
}

#[test]
fn reauth_interval_minutes_rejects_non_numeric_environment_value() {
  let directory = tempfile::TempDir::new().unwrap();
  let error = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(directory.path().join("data")),
      ..Default::default()
    },
    EnvironmentOverrides {
      reauth_interval_minutes: Some("an-hour".into()),
      ..Default::default()
    },
  )
  .unwrap_err();
  assert!(
    format!("{error:#}").contains("invalid DOPBASE_REAUTH_INTERVAL_MINUTES"),
    "{error:#}"
  );
}

#[test]
fn trusted_proxies_read_from_file_and_environment() {
  let directory = tempfile::TempDir::new().unwrap();
  let data_dir = directory.path().join("data");
  fs::create_dir_all(&data_dir).unwrap();
  let config_path = data_dir.join(SERVER_CONFIG_FILENAME);
  let overrides = ServerOverrides {
    data_dir: Some(data_dir.clone()),
    ..Default::default()
  };
  let networks = |config: &ServerConfig| {
    config
      .trusted_proxies
      .iter()
      .map(ToString::to_string)
      .collect::<Vec<_>>()
  };

  // Unset trusts no proxy.
  assert!(ServerConfig::default().trusted_proxies.is_empty());

  fs::write(
    &config_path,
    "trusted_proxies = [\"10.0.0.0/8\", \"::1\"]\n",
  )
  .unwrap();
  let from_file =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();
  assert_eq!(networks(&from_file), ["10.0.0.0/8", "::1/128"]);

  // The environment variable wins over the file.
  let from_environment = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      trusted_proxies: Some("172.16.0.0/12, 127.0.0.1".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(
    networks(&from_environment),
    ["172.16.0.0/12", "127.0.0.1/32"]
  );

  fs::write(&config_path, "trusted_proxies = [\"10.0.0.0/33\"]\n").unwrap();
  let error =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap_err();
  assert!(format!("{error:#}").contains("trusted_proxies"), "{error}");
  fs::remove_file(&config_path).unwrap();
  let error = ServerConfig::load_with_environment(
    &overrides,
    EnvironmentOverrides {
      trusted_proxies: Some("proxy.internal".into()),
      ..Default::default()
    },
  )
  .unwrap_err();
  assert!(
    format!("{error:#}").contains("invalid DOPBASE_TRUSTED_PROXIES"),
    "{error}"
  );
}

#[test]
fn features_are_off_unless_the_file_or_environment_turns_them_on() {
  assert_eq!(ServerConfig::default().features, Features::default());
  let load = |file: Option<&str>, environment: EnvironmentOverrides| {
    let directory = tempfile::TempDir::new().unwrap();
    let data_dir = directory.path().join("data");
    fs::create_dir_all(&data_dir).unwrap();
    if let Some(contents) = file {
      fs::write(data_dir.join(SERVER_CONFIG_FILENAME), contents).unwrap();
    }
    ServerConfig::load_with_environment(
      &ServerOverrides {
        data_dir: Some(data_dir),
        ..Default::default()
      },
      environment,
    )
  };
  let off = load(None, EnvironmentOverrides::default()).unwrap();
  assert!(off.features.list().is_empty());

  let file = load(
    Some(
      "sso = true\nrbac = true\nrbac_roles = true\nsecret_references = true\nsecret_editor = true\n",
    ),
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(file.features, Features::all());
  assert_eq!(
    file.features.list(),
    [
      Feature::Sso,
      Feature::Rbac,
      Feature::RbacRoles,
      Feature::SecretReferences,
      Feature::SecretEditor
    ]
  );

  // The environment wins over the file.
  let environment = load(
    Some("sso = true\nrbac = true\nsecret_references = true\n"),
    EnvironmentOverrides {
      sso: Some("false".into()),
      rbac_roles: Some("true".into()),
      secret_references: Some("false".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(
    environment.features.list(),
    [Feature::Rbac, Feature::RbacRoles]
  );
  let references = load(
    None,
    EnvironmentOverrides {
      secret_references: Some("true".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(references.features.list(), [Feature::SecretReferences]);
  let editor = load(
    Some("secret_editor = false\n"),
    EnvironmentOverrides {
      secret_editor: Some("true".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(editor.features.list(), [Feature::SecretEditor]);

  for (name, environment) in [
    (
      "invalid DOPBASE_SSO",
      EnvironmentOverrides {
        sso: Some("yes".into()),
        ..Default::default()
      },
    ),
    (
      "invalid DOPBASE_RBAC",
      EnvironmentOverrides {
        rbac: Some("1".into()),
        ..Default::default()
      },
    ),
    (
      "invalid DOPBASE_RBAC_ROLES",
      EnvironmentOverrides {
        rbac_roles: Some("on".into()),
        ..Default::default()
      },
    ),
    (
      "invalid DOPBASE_SECRET_REFERENCES",
      EnvironmentOverrides {
        secret_references: Some("yes".into()),
        ..Default::default()
      },
    ),
    (
      "invalid DOPBASE_SECRET_EDITOR",
      EnvironmentOverrides {
        secret_editor: Some("on".into()),
        ..Default::default()
      },
    ),
  ] {
    assert!(format!("{:#}", load(None, environment).unwrap_err()).contains(name));
  }

  // No people limit unless one is set; 0 means no limit, like
  // audit_retention_days.
  assert_eq!(off.features.max_users, 0);
  let rbac = |extra: &str| format!("rbac = true\n{extra}");
  let file = load(
    Some(&rbac("rbac_max_users = 5\n")),
    EnvironmentOverrides::default(),
  )
  .unwrap();
  assert_eq!(file.features.user_limit(), Some(5));
  let lifted = load(
    Some(&rbac("rbac_max_users = 5\n")),
    EnvironmentOverrides {
      rbac_max_users: Some("0".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(lifted.features.user_limit(), None);
  let environment = load(
    Some(&rbac("")),
    EnvironmentOverrides {
      rbac_max_users: Some("3".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(environment.features.user_limit(), Some(3));
  for value in ["-1", "five", "1.5", ""] {
    let error = load(
      None,
      EnvironmentOverrides {
        rbac_max_users: Some(value.into()),
        ..Default::default()
      },
    )
    .unwrap_err();
    assert!(
      format!("{error:#}").contains("invalid DOPBASE_RBAC_MAX_USERS"),
      "{value}: {error:#}"
    );
  }
  assert!(
    load(
      Some("rbac_max_users = -1\n"),
      EnvironmentOverrides::default()
    )
    .is_err()
  );
}

#[test]
fn a_people_limit_without_rbac_starts_with_a_warning_and_does_nothing() {
  let directory = tempfile::TempDir::new().unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(directory.path().into()),
      ..Default::default()
    },
    EnvironmentOverrides {
      rbac_max_users: Some("5".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert_eq!(config.features.user_limit(), None);
  let warning = config.features_warning().unwrap();
  assert!(warning.contains("DOPBASE_RBAC_MAX_USERS"), "{warning}");
  assert!(warning.contains("DOPBASE_RBAC=true"), "{warning}");
  assert!(!warning.contains("custom roles"), "{warning}");
}

#[test]
fn rbac_roles_without_rbac_starts_with_a_warning_and_stays_off() {
  let directory = tempfile::TempDir::new().unwrap();
  let config = ServerConfig::load_with_environment(
    &ServerOverrides {
      data_dir: Some(directory.path().into()),
      ..Default::default()
    },
    EnvironmentOverrides {
      rbac_roles: Some("true".into()),
      ..Default::default()
    },
  )
  .unwrap();
  assert!(!config.features.enabled(Feature::RbacRoles));
  assert!(config.features.list().is_empty());
  let warning = config.features_warning().unwrap();
  assert!(warning.contains("DOPBASE_RBAC_ROLES"));
  assert!(warning.contains("DOPBASE_RBAC=true"));

  let both = Features {
    rbac: true,
    rbac_roles: true,
    ..Features::default()
  };
  assert!(both.enabled(Feature::RbacRoles));
  assert!(ServerConfig::default().features_warning().is_none());
}

#[test]
fn disabled_features_block_their_capabilities() {
  use app::services::authx::Capability;
  let gated = [
    Capability::SsoManage,
    Capability::GroupsManage,
    Capability::GrantsManage,
    Capability::RolesManage,
  ];
  let all = Features::all();
  assert!(!gated.iter().any(|capability| all.blocks(*capability)));
  let off = Features::default();
  for capability in gated {
    assert!(off.blocks(capability), "{capability:?}");
  }
  // Offboarding and AI agents never depend on a feature.
  for capability in [
    Capability::UsersView,
    Capability::UsersManage,
    Capability::AgentsView,
    Capability::AgentsManage,
  ] {
    assert!(!off.blocks(capability), "{capability:?}");
  }
  let roles_off = Features {
    sso: true,
    rbac: true,
    rbac_roles: false,
    max_users: 0,
    secret_references: true,
    secret_editor: true,
  };
  let blocked: Vec<_> = gated
    .into_iter()
    .filter(|capability| roles_off.blocks(*capability))
    .collect();
  assert_eq!(blocked, [Capability::RolesManage]);
}

#[test]
fn validation_names_the_setting_that_breaks_its_rule() {
  for (config, setting) in [
    (
      ServerConfig {
        version: 2,
        ..Default::default()
      },
      "configuration version",
    ),
    (
      ServerConfig {
        public_url: "ftp://secrets.example.com".into(),
        public_url_source: PublicUrlSource::Explicit,
        ..Default::default()
      },
      "public_url must be an absolute HTTP or HTTPS URL",
    ),
    (
      ServerConfig {
        public_url: "https://localhost:8840".into(),
        public_url_source: PublicUrlSource::LoopbackDefault,
        ..Default::default()
      },
      "derived public_url",
    ),
    (
      ServerConfig {
        bind_address: "0.0.0.0:8840".into(),
        public_url_source: PublicUrlSource::LoopbackDefault,
        ..Default::default()
      },
      "non-loopback bind address",
    ),
    (
      ServerConfig {
        bind_address: "0.0.0.0:8840".into(),
        public_url: "http://SERVER_HOST:9000".into(),
        public_url_source: PublicUrlSource::NetworkPlaceholder,
        ..Default::default()
      },
      "must use the SERVER_HOST placeholder",
    ),
    (
      ServerConfig {
        database_url: "postgres://localhost/dopbase".into(),
        ..Default::default()
      },
      "database_url",
    ),
    (
      ServerConfig {
        shutdown_grace_seconds: 0,
        ..Default::default()
      },
      "shutdown_grace_seconds",
    ),
    (
      ServerConfig {
        master_key: app::config::MasterKeyConfig {
          provider: "vault".into(),
          path: "master.key".into(),
        },
        ..Default::default()
      },
      "master-key provider",
    ),
    (
      ServerConfig {
        master_key: app::config::MasterKeyConfig {
          provider: "file".into(),
          path: "".into(),
        },
        ..Default::default()
      },
      "master_key.path",
    ),
  ] {
    let error = config.validate().unwrap_err().to_string();
    assert!(error.contains(setting), "{setting}: {error}");
  }
}

#[test]
fn a_cli_shutdown_grace_period_wins_over_the_config_file() {
  let directory = tempfile::TempDir::new().unwrap();
  fs::write(
    directory.path().join(SERVER_CONFIG_FILENAME),
    "shutdown_grace_seconds = 10\n",
  )
  .unwrap();
  let overrides = ServerOverrides {
    data_dir: Some(directory.path().to_path_buf()),
    shutdown_grace_seconds: Some(45),
    ..Default::default()
  };

  let config =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();

  assert_eq!(config.shutdown_grace_seconds, 45);
}

#[test]
fn a_master_key_path_under_home_expands_the_tilde() {
  let directory = tempfile::TempDir::new().unwrap();
  let home = std::env::home_dir().unwrap();
  for (given, expected) in [
    ("~", home.clone()),
    (
      "~/dopbase-keys/master.key",
      home.join("dopbase-keys/master.key"),
    ),
  ] {
    let overrides = ServerOverrides {
      data_dir: Some(directory.path().to_path_buf()),
      master_key_path: Some(given.into()),
      ..Default::default()
    };

    let config =
      ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();

    assert_eq!(config.master_key.path, expected, "{given}");
  }
}

#[test]
fn a_relative_master_key_path_resolves_against_the_working_directory() {
  let directory = tempfile::TempDir::new().unwrap();
  let overrides = ServerOverrides {
    data_dir: Some(directory.path().to_path_buf()),
    master_key_path: Some("keys/master.key".into()),
    ..Default::default()
  };

  let config =
    ServerConfig::load_with_environment(&overrides, EnvironmentOverrides::default()).unwrap();

  assert_eq!(
    config.master_key.path,
    std::env::current_dir().unwrap().join("keys/master.key")
  );
}
