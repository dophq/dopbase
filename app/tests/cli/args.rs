use app::cli::args::{
  AdminCommand, AuditCommand, AuditFilters, Cli, Command, ExportArgs, ExportFile, ImportArgs,
  InitArgs, RunArgs, SecretCommand, ServerCommand,
};
use app::cli::secret_format::{ExportFormat, SecretFormat};
use clap::{CommandFactory, Parser, error::ErrorKind};
use std::process::Command as ProcessCommand;

fn contextual_help(arguments: &[&str]) -> String {
  let error = Cli::try_parse_with_help_from(arguments).unwrap_err();
  assert!(
    matches!(
      error.kind(),
      ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
    ),
    "unexpected error for {arguments:?}: {error}"
  );
  error.to_string()
}

#[test]
fn factory_reset_parses_no_backup() {
  let cli = Cli::try_parse_from(["dopbase", "admin", "factory-reset", "--no-backup"]).unwrap();
  let Command::Admin {
    command: AdminCommand::FactoryReset { no_backup, .. },
  } = cli.command
  else {
    panic!("expected factory-reset command");
  };
  assert!(no_backup);
}

#[test]
fn passcode_ttl_defaults_to_a_minute_and_stays_in_range() {
  let ttl = |arguments: &[&str]| {
    let mut all = vec!["dopbase", "admin", "passcode", "root@dopbase.com"];
    all.extend_from_slice(arguments);
    Cli::try_parse_from(all).map(|cli| match cli.command {
      Command::Admin {
        command: AdminCommand::Passcode { ttl, .. },
      } => ttl,
      other => panic!("expected passcode command, got {other:?}"),
    })
  };
  assert_eq!(ttl(&[]).unwrap(), 60);
  assert_eq!(ttl(&["--ttl", "15"]).unwrap(), 15);
  assert_eq!(ttl(&["--ttl", "600"]).unwrap(), 600);
  for refused in ["14", "601", "0", "-5", "soon"] {
    assert!(ttl(&["--ttl", refused]).is_err(), "{refused}");
  }
}

#[test]
fn run_rejects_token_flags_before_the_child_separator() {
  for flag in ["-t", "--token"] {
    assert!(
      Cli::try_parse_from([
        "dopbase",
        "run",
        "env_482731",
        flag,
        "private-token",
        "--",
        "printenv",
      ])
      .is_err()
    );
  }
}

#[test]
fn run_preserves_child_token_flags_after_the_separator() {
  let cli = Cli::try_parse_from([
    "dopbase",
    "run",
    "env_482731",
    "--",
    "printenv",
    "--token",
    "child-value",
    "-t",
  ])
  .unwrap();
  let Command::Run(RunArgs { command, .. }) = cli.command else {
    panic!("expected run command");
  };
  assert_eq!(command, ["printenv", "--token", "child-value", "-t"]);
}

#[test]
fn run_takes_a_shell_string_with_c_or_command() {
  for flag in ["-c", "--command"] {
    let cli = Cli::try_parse_from([
      "dopbase",
      "run",
      "env_482731",
      flag,
      "npm run migrate && npm start",
    ])
    .unwrap();
    let Command::Run(RunArgs {
      environment,
      shell_command,
      command,
      ..
    }) = cli.command
    else {
      panic!("expected run command");
    };
    assert_eq!(environment.as_deref(), Some("env_482731"));
    assert_eq!(
      shell_command.as_deref(),
      Some("npm run migrate && npm start")
    );
    assert!(command.is_empty());
  }
  // Both forms still parse: `run` refuses them before signing in, with a
  // message that names both.
  let cli = Cli::try_parse_from(["dopbase", "run", "-c", "true", "--", "true"]).unwrap();
  let Command::Run(RunArgs {
    shell_command,
    command,
    ..
  }) = cli.command
  else {
    panic!("expected run command");
  };
  assert_eq!(shell_command.as_deref(), Some("true"));
  assert_eq!(command, ["true"]);
  // `-c` after `--` belongs to the child.
  let cli = Cli::try_parse_from(["dopbase", "run", "--", "sh", "-c", "exit 7"]).unwrap();
  let Command::Run(RunArgs {
    shell_command,
    command,
    ..
  }) = cli.command
  else {
    panic!("expected run command");
  };
  assert_eq!(shell_command, None);
  assert_eq!(command, ["sh", "-c", "exit 7"]);
}

#[test]
fn run_selection_flags_repeat_and_split_on_commas() {
  let cli = Cli::try_parse_from([
    "dopbase",
    "run",
    "env_482731",
    "--only",
    "API_KEY,DATABASE_URL",
    "--only",
    "OPTIONAL_KEY",
    "--allow-missing",
    "--preserve-env",
    "PORT",
    "--preserve-env",
    "LOG_LEVEL,TZ",
    "--",
    "printenv",
    "--only",
    "child-value",
  ])
  .unwrap();
  let Command::Run(RunArgs {
    only,
    allow_missing,
    preserve_env,
    command,
    ..
  }) = cli.command
  else {
    panic!("expected run command");
  };
  assert_eq!(only, ["API_KEY", "DATABASE_URL", "OPTIONAL_KEY"]);
  assert!(allow_missing);
  assert_eq!(preserve_env, ["PORT", "LOG_LEVEL", "TZ"]);
  assert_eq!(command, ["printenv", "--only", "child-value"]);
}

#[test]
fn run_selection_flags_reject_empty_or_invalid_keys() {
  for arguments in [
    &["--only", ""][..],
    &["--only", "API_KEY,,DATABASE_URL"],
    &["--only", "1KEY"],
    &["--preserve-env", "PORT="],
    &["--allow-missing"],
  ] {
    let mut argv = vec!["dopbase", "run", "env_482731"];
    argv.extend_from_slice(arguments);
    argv.extend_from_slice(&["--", "true"]);
    assert!(Cli::try_parse_from(&argv).is_err(), "{arguments:?}");
  }
}

#[test]
fn export_only_repeats_and_splits_on_commas() {
  let cli = Cli::try_parse_from([
    "dopbase",
    "export",
    "env_482731",
    "--stdout",
    "--only",
    "API_KEY,DATABASE_URL",
    "--only",
    "OPTIONAL_KEY",
    "--allow-missing",
  ])
  .unwrap();
  let Command::Export(ExportArgs {
    only,
    allow_missing,
    ..
  }) = cli.command
  else {
    panic!("expected export command");
  };
  assert_eq!(only, ["API_KEY", "DATABASE_URL", "OPTIONAL_KEY"]);
  assert!(allow_missing);
}

#[test]
fn export_only_rejects_invalid_keys_and_a_lone_allow_missing() {
  for arguments in [
    &["--only", "1KEY"][..],
    &["--only", "API_KEY,,DATABASE_URL"],
    &["--allow-missing"],
  ] {
    let mut argv = vec!["dopbase", "export", "env_482731", "--stdout"];
    argv.extend_from_slice(arguments);
    assert!(Cli::try_parse_from(&argv).is_err(), "{arguments:?}");
  }
}

#[test]
fn login_does_not_accept_the_short_token_flag() {
  assert!(Cli::try_parse_from(["dopbase", "login", "-t"]).is_err());
}

#[test]
fn version_flags_print_only_the_prefixed_version() {
  let expected = format!("v{}\n", env!("CARGO_PKG_VERSION"));
  for flag in ["-v", "-V", "--version"] {
    let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
      .arg(flag)
      .output()
      .unwrap();
    assert!(output.status.success(), "{flag}: {output:?}");
    assert_eq!(output.stdout, expected.as_bytes(), "{flag}");
    assert!(output.stderr.is_empty(), "{flag}: {output:?}");
  }
}

#[test]
fn global_output_flag_works_before_or_after_the_command() {
  let before = Cli::try_parse_from(["dopbase", "--json", "env", "list", "billing"]).unwrap();
  let after = Cli::try_parse_from(["dopbase", "env", "list", "billing", "--json"]).unwrap();
  assert!(before.json);
  assert!(after.json);
}

// The commands that managed the background server still parse, with
// whatever followed them, so an old script reaches the notice.
#[test]
fn removed_server_commands_still_parse_with_their_old_flags() {
  for arguments in [
    vec!["dopbase", "server", "logs", "--clean", "--watch"],
    vec!["dopbase", "server", "logs", "--lines", "50"],
    vec!["dopbase", "server", "stop", "--timeout", "30"],
    vec!["dopbase", "server", "restart", "--timeout", "30"],
    vec!["dopbase", "server", "up", "--port", "9000", "--docs"],
    vec!["dopbase", "server", "down", "--timeout", "30"],
  ] {
    let cli = Cli::try_parse_from(arguments.clone()).unwrap();
    assert!(
      matches!(
        cli.command,
        Command::Server {
          command: ServerCommand::Logs(_)
            | ServerCommand::Stop(_)
            | ServerCommand::Restart(_)
            | ServerCommand::Up(_)
            | ServerCommand::Down(_)
        }
      ),
      "{arguments:?}"
    );
  }
}

#[test]
fn default_environment_requires_a_value_or_clear() {
  assert!(Cli::try_parse_from(["dopbase", "env", "default"]).is_err());
  assert!(
    Cli::try_parse_from(["dopbase", "env", "default", "billing/production", "--clear",]).is_err()
  );
}

#[test]
fn status_replaces_config_command() {
  let cli = Cli::try_parse_from(["dopbase", "status"]).unwrap();
  assert!(matches!(cli.command, Command::Status));
  assert!(Cli::try_parse_from(["dopbase", "config"]).is_err());
}

#[test]
fn docs_flags_last_flag_wins() {
  let cli = Cli::try_parse_from(["dopbase", "server", "start", "--docs", "--no-docs"]).unwrap();
  let Command::Server {
    command: ServerCommand::Start(args),
  } = cli.command
  else {
    panic!("expected server start");
  };
  assert_eq!(args.launch.docs(), Some(false));
  let cli =
    Cli::try_parse_from(["dopbase", "server", "start", "-b", "--no-docs", "--docs"]).unwrap();
  let Command::Server {
    command: ServerCommand::Start(args),
  } = cli.command
  else {
    panic!("expected server start");
  };
  // `-b` is accepted so the handler can say it was removed.
  assert!(args.background);
  assert_eq!(args.launch.docs(), Some(true));
  let cli = Cli::try_parse_from(["dopbase", "server", "start"]).unwrap();
  let Command::Server {
    command: ServerCommand::Start(args),
  } = cli.command
  else {
    panic!("expected server start");
  };
  assert_eq!(args.launch.docs(), None);
}

#[test]
fn port_and_host_flags_parse() {
  let cli = Cli::try_parse_from([
    "dopbase", "server", "start", "--port", "9000", "--host", "0.0.0.0",
  ])
  .unwrap();
  let Command::Server {
    command: ServerCommand::Start(args),
  } = cli.command
  else {
    panic!("expected server start");
  };
  assert_eq!(args.launch.port, Some(9000));
  assert_eq!(args.launch.host.as_deref(), Some("0.0.0.0"));
}

#[test]
fn removed_server_forms_are_rejected() {
  for arguments in [
    vec!["dopbase", "serve"],
    vec!["dopbase", "stop"],
    vec!["dopbase", "server", "run"],
    vec!["dopbase", "server", "start", "--supervised"],
    vec![
      "dopbase",
      "server",
      "start",
      "--bind-address",
      "127.0.0.1:9000",
    ],
    vec![
      "dopbase",
      "server",
      "start",
      "--database-url",
      "sqlite://other.db",
    ],
  ] {
    assert!(Cli::try_parse_from(arguments).is_err());
  }
}

#[test]
fn rejects_conflicting_file_options() {
  assert!(
    Cli::try_parse_from([
      "dopbase",
      "import",
      "billing/production",
      ".env",
      "--dry-run",
      "--replace",
    ])
    .is_err()
  );
  assert!(
    Cli::try_parse_from([
      "dopbase",
      "export",
      "billing/production",
      "--output",
      "secrets.env",
      "--stdout",
    ])
    .is_err()
  );
}

#[test]
fn secret_commands_parse_format_options() {
  let interactive_init = Cli::try_parse_from(["dopbase", "init"]).unwrap();
  assert!(matches!(
    interactive_init.command,
    Command::Init(InitArgs {
      target: None,
      from: None,
      format: None,
    })
  ));

  let init = Cli::try_parse_from([
    "dopbase",
    "init",
    "storefront/development",
    "--from",
    "-",
    "--format",
    "yaml",
  ])
  .unwrap();
  assert!(matches!(
    init.command,
    Command::Init(InitArgs {
      format: Some(SecretFormat::Yaml),
      ..
    })
  ));

  let import = Cli::try_parse_from([
    "dopbase",
    "import",
    "storefront/development",
    "secrets.data",
    "--format",
    "json",
  ])
  .unwrap();
  assert!(matches!(
    import.command,
    Command::Import(ImportArgs {
      format: Some(SecretFormat::Json),
      ..
    })
  ));

  let toml_init = Cli::try_parse_from([
    "dopbase",
    "init",
    "storefront/development",
    "--from",
    "secrets.toml",
    "--format",
    "toml",
  ])
  .unwrap();
  assert!(matches!(
    toml_init.command,
    Command::Init(InitArgs {
      format: Some(SecretFormat::Toml),
      ..
    })
  ));

  let toml_import = Cli::try_parse_from([
    "dopbase",
    "import",
    "storefront/development",
    "secrets.toml",
    "--format",
    "toml",
  ])
  .unwrap();
  assert!(matches!(
    toml_import.command,
    Command::Import(ImportArgs {
      format: Some(SecretFormat::Toml),
      ..
    })
  ));

  let export = Cli::try_parse_from([
    "dopbase",
    "export",
    "storefront/development",
    "--output",
    "secrets.yml",
    "--format",
    "dotenv",
  ])
  .unwrap();
  assert!(matches!(
    export.command,
    Command::Export(ExportArgs {
      format: Some(ExportFormat::Dotenv),
      ..
    })
  ));

  let toml_export = Cli::try_parse_from([
    "dopbase",
    "export",
    "storefront/development",
    "--output",
    "secrets.toml",
    "--format",
    "toml",
  ])
  .unwrap();
  assert!(matches!(
    toml_export.command,
    Command::Export(ExportArgs {
      format: Some(ExportFormat::Toml),
      ..
    })
  ));

  let docker_export = Cli::try_parse_from([
    "dopbase",
    "export",
    "storefront/development",
    "--stdout",
    "--format",
    "docker",
  ])
  .unwrap();
  assert!(matches!(
    docker_export.command,
    Command::Export(ExportArgs {
      format: Some(ExportFormat::Docker),
      ..
    })
  ));

  let shell_export = Cli::try_parse_from([
    "dopbase",
    "export",
    "storefront/development",
    "--stdout",
    "--format",
    "shell",
  ])
  .unwrap();
  assert!(matches!(
    shell_export.command,
    Command::Export(ExportArgs {
      format: Some(ExportFormat::Shell),
      ..
    })
  ));

  for command in ["init", "import"] {
    let mut args = vec!["dopbase", command, "storefront/development"];
    if command == "init" {
      args.extend(["--from", ".env"]);
    } else {
      args.push(".env");
    }
    args.extend(["--format", "docker"]);
    assert!(Cli::try_parse_from(args).is_err());
  }

  assert!(
    Cli::try_parse_from([
      "dopbase",
      "init",
      "storefront",
      "development",
      "--from",
      ".env",
    ])
    .is_err()
  );
  assert!(Cli::try_parse_from(["dopbase", "env", "create", "storefront", "development"]).is_err());

  Cli::try_parse_from(["dopbase", "init", "storefront/development"]).unwrap();
  for arguments in [
    vec!["dopbase", "init", "--from", ".env"],
    vec!["dopbase", "init", "--format", "dotenv"],
  ] {
    assert!(Cli::try_parse_from(arguments).is_err());
  }
}

#[test]
fn validates_qualified_environment_creation_targets() {
  for target in ["storefront/development", "prj_01JTEST/development"] {
    Cli::try_parse_from(["dopbase", "env", "create", target]).unwrap();
  }

  for target in [
    "storefront",
    "/development",
    "storefront/",
    "storefront/dev/extra",
    "storefront/Development",
  ] {
    let error = Cli::try_parse_from(["dopbase", "env", "create", target]).unwrap_err();
    assert_eq!(
      error.kind(),
      ErrorKind::ValueValidation,
      "{target}: {error}"
    );
  }

  for target in ["prj_01JTEST/development", "env_482731/development"] {
    let error = Cli::try_parse_from(["dopbase", "init", target, "--from", ".env"]).unwrap_err();
    assert_eq!(
      error.kind(),
      ErrorKind::ValueValidation,
      "{target}: {error}"
    );
  }
}

#[test]
fn top_level_help_lists_common_server_options() {
  let mut command = Cli::command();
  let version = command
    .get_arguments()
    .find(|argument| argument.get_long() == Some("version"))
    .unwrap();
  assert_eq!(version.get_short(), Some('v'));
  assert!(
    version
      .get_visible_short_aliases()
      .is_some_and(|aliases| aliases.contains(&'V'))
  );
  let help = command.render_long_help().to_string();
  assert!(help.contains("Common server options:"), "{help}");
  assert!(help.contains("--host <HOST>"), "{help}");
  assert!(help.contains("--port <PORT>"), "{help}");
}

#[test]
fn top_level_help_keeps_to_the_quickstart_and_common_options() {
  let help = Cli::command().render_long_help().to_string();
  assert!(help.contains("Quickstart:"), "{help}");
  assert!(
    help.contains(
      "dopbase secret set myapp/dev API_KEY     # prompts for the value, the web UI works too"
    ),
    "{help}"
  );
  // Environment variables are documented in the guides, not in --help.
  assert!(!help.contains("Environment variables:"), "{help}");
  assert!(help.contains("Run 'dopbase help <command>'"), "{help}");
}

#[test]
fn every_public_command_help_has_examples() {
  fn check(
    command: &mut clap::Command,
    parent: &str,
  ) {
    for subcommand in command.get_subcommands_mut() {
      if subcommand.get_name() == "help" || subcommand.is_hide_set() {
        continue;
      }
      let path = format!("{parent} {}", subcommand.get_name());
      let help = subcommand.render_long_help().to_string();
      assert!(help.contains("Examples:"), "{path}: {help}");
      check(subcommand, &path);
    }
  }

  check(&mut Cli::command(), "dopbase");
}

#[test]
fn every_visible_argument_has_a_description() {
  fn check(
    command: &clap::Command,
    parent: &str,
  ) {
    for argument in command.get_arguments() {
      if argument.is_hide_set() || matches!(argument.get_id().as_str(), "help" | "version") {
        continue;
      }
      assert!(
        argument.get_help().is_some(),
        "{parent}: argument '{}' has no help text",
        argument.get_id()
      );
    }

    for subcommand in command.get_subcommands() {
      if subcommand.get_name() == "help" || subcommand.is_hide_set() {
        continue;
      }
      check(subcommand, &format!("{parent} {}", subcommand.get_name()));
    }
  }

  check(&Cli::command(), "dopbase");
}

#[test]
fn missing_subcommands_show_contextual_help() {
  let cases: &[(&[&str], &str)] = &[
    (&["dopbase"], "Quickstart:"),
    (&["dopbase", "server"], "dopbase server start --port 9000"),
    (
      &["dopbase", "project"],
      "dopbase project create payment-service",
    ),
    (
      &["dopbase", "env"],
      "dopbase env show payment-service/production",
    ),
    (
      &["dopbase", "secret"],
      "dopbase secret list payment-service/production",
    ),
    (
      &["dopbase", "token"],
      "dopbase token create payment-service/production --name deploy",
    ),
    (&["dopbase", "cache"], "dopbase cache clean --all --yes"),
    (
      &["dopbase", "admin"],
      "dopbase admin reset-password admin@dopbase.com",
    ),
  ];

  for (arguments, expected) in cases {
    let help = contextual_help(arguments);
    assert!(help.contains("Usage:"), "{arguments:?}: {help}");
    assert!(help.contains(expected), "{arguments:?}: {help}");
  }
}

#[test]
fn audit_filters_still_accept_the_old_environment_flag() {
  let cli = Cli::try_parse_from(["dopbase", "audit", "list", "--environment", "a/b"]).unwrap();
  let Command::Audit {
    command: AuditCommand::List { filters, .. },
  } = cli.command
  else {
    panic!("expected audit list");
  };
  assert_eq!(filters.environment.as_deref(), Some("a/b"));
}

#[test]
fn exports_refuse_force_without_an_output_file() {
  // Both can be redirected into a file, so stdout has to stay empty.
  for (arguments, reason) in [
    (
      &["export", "a/b", "--stdout", "--force"][..],
      "error: the argument '--stdout' cannot be used with '--force'\n",
    ),
    (
      &["audit", "export", "--force"],
      "error: --force needs --output <FILE>\n\nUsage: dopbase audit export ",
    ),
  ] {
    let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
      .args(arguments)
      .output()
      .unwrap();

    assert_eq!(output.status.code(), Some(2), "{arguments:?}");
    assert!(output.stdout.is_empty(), "{arguments:?}: {output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.starts_with(reason), "{arguments:?}: {stderr}");
  }
}

#[test]
fn token_create_refuses_a_role_other_than_runner() {
  let error = Cli::try_parse_from(["dopbase", "token", "create", "a/b", "--role", "admin"])
    .expect_err("only runner is a role here");
  assert_eq!(error.kind(), ErrorKind::InvalidValue);
  assert!(
    error.to_string().contains("[possible values: runner]"),
    "{error}"
  );
}

#[test]
fn token_create_expiry_flag_accepts_hours_and_days_up_to_a_year() {
  for value in ["1h", "1d", "365d"] {
    assert!(
      Cli::try_parse_from([
        "dopbase",
        "token",
        "create",
        "env_123456",
        "--name",
        "deploy",
        "--expires-in",
        value
      ])
      .is_ok(),
      "rejected {value}"
    );
  }
  // Runner tokens always expire, within a year.
  for value in ["30m", "never", "366d", "8761h"] {
    assert!(
      Cli::try_parse_from([
        "dopbase",
        "token",
        "create",
        "env_123456",
        "--name",
        "deploy",
        "--expires-in",
        value
      ])
      .is_err(),
      "accepted {value}"
    );
  }
  // A malformed value gets the runner rule, not the shared one that
  // offers `never` and three years.
  let error = Cli::try_parse_from([
    "dopbase",
    "token",
    "create",
    "env_123456",
    "--name",
    "deploy",
    "--expires-in",
    "30m",
  ])
  .unwrap_err()
  .to_string();
  assert!(error.contains("up to 365d"), "{error}");
  assert!(!error.contains("Use never"), "{error}");
}

#[test]
fn audit_verify_anchor_takes_a_sequence_and_a_full_hash() {
  let hash = "9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B2B0B822CD15D6C15B0F00A08";
  let cli = Cli::try_parse_from([
    "dopbase",
    "audit",
    "verify",
    "--anchor",
    &format!("42:{hash}"),
  ])
  .unwrap();
  let Command::Audit {
    command: AuditCommand::Verify {
      anchor: Some((seq, parsed)),
    },
  } = cli.command
  else {
    panic!("expected audit verify with an anchor");
  };
  assert_eq!(seq, 42);
  assert_eq!(parsed, hash.to_ascii_lowercase());
  for value in [
    "42",
    "0:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
    "-1:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
    "42:9f86d0",
    "42:zz86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
  ] {
    assert!(
      Cli::try_parse_from(["dopbase", "audit", "verify", "--anchor", value]).is_err(),
      "accepted {value}"
    );
  }
}

#[test]
fn audit_verify_parses_with_the_global_json_flag() {
  let cli = Cli::try_parse_from(["dopbase", "audit", "verify"]).unwrap();
  assert!(matches!(
    cli.command,
    Command::Audit {
      command: AuditCommand::Verify { anchor: None }
    }
  ));
  let cli = Cli::try_parse_from(["dopbase", "--json", "audit", "verify"]).unwrap();
  assert!(cli.json);
  assert!(matches!(
    cli.command,
    Command::Audit {
      command: AuditCommand::Verify { anchor: None }
    }
  ));
}

#[test]
fn audit_list_parses_filters_limit_and_cursor() {
  let cli = Cli::try_parse_from(["dopbase", "audit", "list"]).unwrap();
  let Command::Audit {
    command: AuditCommand::List {
      filters,
      limit,
      cursor,
    },
  } = cli.command
  else {
    panic!("expected audit list");
  };
  assert_eq!(limit, 50);
  assert!(cursor.is_none());
  assert!(filters.action.is_none() && filters.project.is_none());

  let cli = Cli::try_parse_from([
    "dopbase",
    "--json",
    "audit",
    "list",
    "--action",
    "secret.updated",
    "--project",
    "storefront",
    "--env",
    "storefront/production",
    "--actor",
    "admin@dopbase.com",
    "--limit",
    "200",
    "--cursor",
    "MjAyNi0xMC0yM3xhdWRfMQ",
  ])
  .unwrap();
  assert!(cli.json);
  let Command::Audit {
    command: AuditCommand::List {
      filters,
      limit,
      cursor,
    },
  } = cli.command
  else {
    panic!("expected audit list");
  };
  assert_eq!(filters.action.as_deref(), Some("secret.updated"));
  assert_eq!(filters.project.as_deref(), Some("storefront"));
  assert_eq!(
    filters.environment.as_deref(),
    Some("storefront/production")
  );
  assert_eq!(filters.actor.as_deref(), Some("admin@dopbase.com"));
  assert_eq!(limit, 200);
  assert_eq!(cursor.as_deref(), Some("MjAyNi0xMC0yM3xhdWRfMQ"));

  for limit in ["0", "201", "-1"] {
    assert!(
      Cli::try_parse_from(["dopbase", "audit", "list", "--limit", limit]).is_err(),
      "--limit {limit} should be rejected"
    );
  }
}

#[test]
fn secret_history_and_rollback_parse_versions_and_limits() {
  let cli = Cli::try_parse_from(["dopbase", "secret", "history", "app/prod", "API_KEY"]).unwrap();
  let Command::Secret {
    command: SecretCommand::History {
      environment,
      key,
      limit,
      before,
    },
  } = cli.command
  else {
    panic!("expected secret history");
  };
  assert_eq!(
    (environment.as_deref(), key.as_str()),
    (Some("app/prod"), "API_KEY")
  );
  assert_eq!(limit, 50);
  assert!(before.is_none());

  let cli = Cli::try_parse_from([
    "dopbase", "secret", "history", "app/prod", "API_KEY", "--limit", "200", "--before", "7",
  ])
  .unwrap();
  let Command::Secret {
    command: SecretCommand::History { limit, before, .. },
  } = cli.command
  else {
    panic!("expected secret history");
  };
  assert_eq!((limit, before), (200, Some(7)));

  let cli = Cli::try_parse_from(["dopbase", "secret", "rollback", "app/prod", "API_KEY"]).unwrap();
  let Command::Secret {
    command: SecretCommand::Rollback { target, yes },
  } = cli.command
  else {
    panic!("expected secret rollback");
  };
  assert_eq!(
    (target.environment.as_deref(), target.version, yes),
    (Some("app/prod"), None, false)
  );
  let cli = Cli::try_parse_from([
    "dopbase", "secret", "rollback", "app/prod", "API_KEY", "3", "--yes",
  ])
  .unwrap();
  let Command::Secret {
    command: SecretCommand::Rollback { target, yes },
  } = cli.command
  else {
    panic!("expected secret rollback");
  };
  assert_eq!((target.version, yes), (Some(3), true));

  let cli = Cli::try_parse_from([
    "dopbase",
    "secret",
    "get",
    "app/prod",
    "API_KEY",
    "--version",
    "2",
    "--reveal",
  ])
  .unwrap();
  let Command::Secret {
    command: SecretCommand::Get {
      version, reveal, ..
    },
  } = cli.command
  else {
    panic!("expected secret get");
  };
  assert_eq!((version, reveal), (Some(2), true));

  for arguments in [
    &["dopbase", "secret", "history", "e", "K", "--limit", "0"][..],
    &["dopbase", "secret", "history", "e", "K", "--limit", "201"],
    &["dopbase", "secret", "history", "e", "K", "--before", "0"],
    &["dopbase", "secret", "rollback", "e", "K", "0"],
    &["dopbase", "secret", "rollback", "e", "K", "latest"],
    &["dopbase", "secret", "get", "e", "K", "--version", "0"],
  ] {
    assert!(
      Cli::try_parse_from(arguments).is_err(),
      "{arguments:?} should be rejected"
    );
  }
}

#[test]
fn audit_export_parses_its_filters_and_output() {
  let cli = Cli::try_parse_from(["dopbase", "audit", "export"]).unwrap();
  assert!(matches!(
    cli.command,
    Command::Audit {
      command: AuditCommand::Export {
        file: ExportFile {
          output: None,
          force: false,
        },
        limit: None,
        ..
      }
    }
  ));
  let cli = Cli::try_parse_from([
    "dopbase",
    "--json",
    "audit",
    "export",
    "--output",
    "audit.jsonl",
    "--force",
    "--action",
    "secret.updated",
    "--project",
    "fixture",
    "--env",
    "fixture/local",
    "--actor",
    "admin@dopbase.com",
    "--limit",
    "10",
  ])
  .unwrap();
  assert!(cli.json);
  match cli.command {
    Command::Audit {
      command:
        AuditCommand::Export {
          file: ExportFile { output, force },
          filters:
            AuditFilters {
              action,
              project,
              environment,
              actor,
            },
          limit,
        },
    } => {
      assert_eq!(output.unwrap().to_str().unwrap(), "audit.jsonl");
      assert!(force);
      assert_eq!(action.unwrap(), "secret.updated");
      assert_eq!(project.unwrap(), "fixture");
      assert_eq!(environment.unwrap(), "fixture/local");
      assert_eq!(actor.unwrap(), "admin@dopbase.com");
      assert_eq!(limit, Some(10));
    }
    unexpected => {
      let _ = unexpected;
      panic!("expected audit export");
    }
  }
}

#[test]
fn incomplete_secret_commands_show_examples_and_environment_help() {
  let cases: &[(&[&str], &[&str])] = &[
    (
      &["dopbase", "secret", "set"],
      &[
        "Usage: dopbase secret set",
        "dopbase secret set payment-service/production API_KEY",
        "uses a masked prompt and displays * for each character",
      ],
    ),
    (
      &["dopbase", "secret", "get"],
      &[
        "Usage: dopbase secret get",
        "dopbase secret get payment-service/production API_KEY --reveal",
      ],
    ),
    (
      &["dopbase", "secret", "delete"],
      &[
        "Usage: dopbase secret delete",
        "dopbase secret delete payment-service/production API_KEY --yes",
      ],
    ),
    (
      &["dopbase", "secret", "history"],
      &[
        "Usage: dopbase secret history",
        "dopbase secret history payment-service/production API_KEY --before 41",
      ],
    ),
    (
      &["dopbase", "secret", "rollback"],
      &[
        "Usage: dopbase secret rollback",
        "dopbase secret rollback payment-service/production API_KEY 3 --yes",
      ],
    ),
  ];

  for (arguments, expected) in cases {
    let help = contextual_help(arguments);
    assert!(help.contains("Examples:"), "{arguments:?}: {help}");
    assert!(
      help.contains("PROJECT_REF/ENVIRONMENT_NAME"),
      "{arguments:?}: {help}"
    );
    for text in *expected {
      assert!(help.contains(text), "{arguments:?}: {help}");
    }
  }
}

#[test]
fn resource_parameters_use_consistent_value_names() {
  let cases: &[(&[&str], &str)] = &[
    (
      &["dopbase", "init", "--help"],
      "[PROJECT_NAME/ENVIRONMENT_NAME]",
    ),
    (
      &["dopbase", "project", "create", "--help"],
      "<PROJECT_NAME>",
    ),
    (&["dopbase", "project", "show", "--help"], "<PROJECT_REF>"),
    (
      &["dopbase", "project", "rename", "--help"],
      "<PROJECT_REF> <NEW_PROJECT_NAME>",
    ),
    (&["dopbase", "project", "delete", "--help"], "<PROJECT_REF>"),
    (
      &["dopbase", "env", "create", "--help"],
      "<PROJECT_REF/ENVIRONMENT_NAME>",
    ),
    (
      &["dopbase", "env", "clone", "--help"],
      "<PROJECT_REF/SOURCE_ENVIRONMENT_NAME> <NEW_ENVIRONMENT_NAME>",
    ),
    (&["dopbase", "env", "list", "--help"], "[PROJECT_REF]"),
    (
      &["dopbase", "env", "default", "--help"],
      "[ENVIRONMENT_REF]",
    ),
    (&["dopbase", "env", "show", "--help"], "[ENVIRONMENT_REF]"),
    (
      &["dopbase", "env", "rename", "--help"],
      "<ENVIRONMENT_REF> <NEW_ENVIRONMENT_NAME>",
    ),
    (&["dopbase", "env", "delete", "--help"], "<ENVIRONMENT_REF>"),
    (&["dopbase", "env", "edit", "--help"], "[ENVIRONMENT_REF]"),
    (
      &["dopbase", "secret", "list", "--help"],
      "[ENVIRONMENT_REF]",
    ),
    (
      &["dopbase", "secret", "set", "--help"],
      "[ENVIRONMENT_REF] <KEY>",
    ),
    (
      &["dopbase", "secret", "get", "--help"],
      "[ENVIRONMENT_REF] <KEY>",
    ),
    (
      &["dopbase", "secret", "delete", "--help"],
      "[ENVIRONMENT_REF] <KEY>",
    ),
    (
      &["dopbase", "secret", "rollback", "--help"],
      "[ENVIRONMENT_REF] <KEY> [VERSION]",
    ),
    (&["dopbase", "import", "--help"], "[ENVIRONMENT_REF] <PATH>"),
    (&["dopbase", "export", "--help"], "[ENVIRONMENT_REF]"),
    (
      &["dopbase", "token", "create", "--help"],
      "<ENVIRONMENT_REF>",
    ),
    (&["dopbase", "token", "list", "--help"], "<ENVIRONMENT_REF>"),
    (&["dopbase", "run", "--help"], "[ENVIRONMENT_REF]"),
  ];

  for (arguments, expected) in cases {
    let help = contextual_help(arguments);
    assert!(help.contains(expected), "{arguments:?}: {help}");
  }
}

#[test]
fn connect_takes_its_server_without_setting_the_global_one() {
  let cli = Cli::try_parse_from(["dopbase", "connect", "https://example.dopbase.dev"]).unwrap();
  assert_eq!(cli.server, None);
  assert!(
    matches!(
      &cli.command,
      Command::Connect { target, yes: false } if target == "https://example.dopbase.dev"
    ),
    "{:?}",
    cli.command
  );
}

#[test]
fn other_incomplete_commands_show_full_help() {
  let cases: &[&[&str]] = &[
    &["dopbase", "connect"],
    &["dopbase", "project", "rename", "payment-service"],
    &["dopbase", "env", "clone", "payment-service/local"],
    &["dopbase", "import"],
    &["dopbase", "export", "payment-service/production"],
    // The name is optional, so only the environment is missing here.
    &["dopbase", "token", "create"],
    &["dopbase", "run"],
    &["dopbase", "run", "--"],
    &["dopbase", "run", "env_482731"],
    &["dopbase", "admin", "reset-password"],
    &["dopbase", "admin", "passcode"],
    &["dopbase", "restore"],
  ];

  for arguments in cases {
    let help = contextual_help(arguments);
    assert!(help.contains("Usage:"), "{arguments:?}: {help}");
    assert!(help.contains("Example"), "{arguments:?}: {help}");
  }
}

#[test]
fn env_clone_requires_a_qualified_source_and_one_new_name() {
  assert!(
    Cli::try_parse_from([
      "dopbase",
      "env",
      "clone",
      "payment-service/local",
      "production"
    ])
    .is_ok()
  );
  assert!(
    Cli::try_parse_from(["dopbase", "env", "clone", "prj_01JTEST/local", "preview-42"]).is_ok()
  );
  for arguments in [
    vec!["dopbase", "env", "clone", "env_482731", "production"],
    vec![
      "dopbase",
      "env",
      "clone",
      "payment-service/local",
      "payment-service",
      "production",
    ],
    vec![
      "dopbase",
      "env",
      "clone",
      "payment-service/local",
      "Production",
    ],
  ] {
    assert!(Cli::try_parse_from(arguments).is_err());
  }
}

#[test]
fn non_missing_argument_errors_are_preserved() {
  let unknown =
    Cli::try_parse_with_help_from(["dopbase", "secret", "list", "--unknown"]).unwrap_err();
  assert_eq!(unknown.kind(), ErrorKind::UnknownArgument);

  let conflict = Cli::try_parse_with_help_from([
    "dopbase",
    "export",
    "payment-service/production",
    "--output",
    ".env",
    "--stdout",
  ])
  .unwrap_err();
  assert_eq!(conflict.kind(), ErrorKind::ArgumentConflict);
}

#[test]
fn binary_prints_contextual_help_and_keeps_the_usage_error_exit_code() {
  let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
    .args(["secret", "get"])
    .output()
    .unwrap();

  assert_eq!(output.status.code(), Some(2));
  let help = String::from_utf8(output.stdout).unwrap();
  assert!(help.contains("Usage: dopbase secret get"), "{help}");
  assert!(
    help.contains("dopbase secret get payment-service/production API_KEY"),
    "{help}"
  );
  assert!(output.stderr.is_empty());
}

#[test]
fn json_usage_errors_are_one_json_line_on_stderr() {
  for (args, message) in [
    // Without --json this prints help to stdout.
    (&["--json", "secret", "get"][..], "<KEY>"),
    (&["--json", "project"], "a subcommand is required"),
    (&["project", "list", "--nope", "--json"], "'--nope'"),
  ] {
    let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
      .args(args)
      .output()
      .unwrap();

    assert_eq!(output.status.code(), Some(2), "{args:?}");
    assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{args:?}: {stderr}");
    let body: serde_json::Value = serde_json::from_str(&stderr).unwrap();
    assert_eq!(body["success"], false, "{args:?}");
    let text = body["error"]["CLI_USAGE"].as_str().unwrap();
    assert!(text.contains(message), "{args:?}: {text}");
  }
}

#[test]
fn a_child_commands_json_flag_leaves_usage_errors_as_text() {
  let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
    .args(["run", "--nope", "--", "tool", "--json"])
    .output()
    .unwrap();

  assert_eq!(output.status.code(), Some(2));
  let stderr = String::from_utf8(output.stderr).unwrap();
  assert!(
    stderr.starts_with("error: unexpected argument '--nope'"),
    "{stderr}"
  );
}

#[test]
fn json_help_the_user_asked_for_stays_text() {
  let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
    .args(["--json", "project", "--help"])
    .output()
    .unwrap();

  assert_eq!(output.status.code(), Some(0));
  let help = String::from_utf8(output.stdout).unwrap();
  assert!(help.contains("Usage: dopbase project"), "{help}");
}

#[test]
fn parses_each_public_command_and_detects_missing_cases() {
  assert!(Cli::try_parse_from(["dopbase", "secret", "edit", "billing/local"]).is_err());
  fn leaves(
    command: &clap::Command,
    parent: &str,
    paths: &mut std::collections::BTreeSet<String>,
  ) {
    let children = command
      .get_subcommands()
      .filter(|child| !child.is_hide_set() && child.get_name() != "help")
      .collect::<Vec<_>>();
    if children.is_empty() {
      if !parent.is_empty() {
        paths.insert(parent.to_owned());
      }
    } else {
      for child in children {
        let path = if parent.is_empty() {
          child.get_name().to_owned()
        } else {
          format!("{parent} {}", child.get_name())
        };
        leaves(child, &path, paths);
      }
    }
  }
  let cases: &[&[&str]] = &[
    &["dopbase", "server", "setup"],
    &["dopbase", "server", "start"],
    &["dopbase", "server", "status"],
    &["dopbase", "connect", "https://example.dopbase.dev"],
    &["dopbase", "login"],
    &["dopbase", "logout"],
    &["dopbase", "status"],
    &["dopbase", "init", "billing/local", "--from", ".env"],
    &["dopbase", "project", "create", "billing"],
    &["dopbase", "project", "list"],
    &["dopbase", "project", "show", "billing"],
    &["dopbase", "project", "rename", "billing", "payments"],
    &["dopbase", "project", "delete", "billing"],
    &["dopbase", "env", "default", "billing/local"],
    &["dopbase", "env", "create", "billing/local"],
    &["dopbase", "env", "clone", "billing/local", "production"],
    &["dopbase", "env", "list"],
    &["dopbase", "env", "show", "billing/local"],
    &["dopbase", "env", "rename", "billing/local", "production"],
    &["dopbase", "env", "delete", "billing/local"],
    &[
      "dopbase",
      "env",
      "edit",
      "billing/local",
      "--editor",
      "hx",
      "--dry-run",
    ],
    &["dopbase", "secret", "list", "billing/local"],
    &["dopbase", "secret", "set", "billing/local", "API_KEY"],
    &["dopbase", "secret", "get", "billing/local", "API_KEY"],
    &["dopbase", "secret", "delete", "billing/local", "API_KEY"],
    &["dopbase", "secret", "history", "billing/local", "API_KEY"],
    &["dopbase", "secret", "rollback", "billing/local", "API_KEY"],
    &["dopbase", "import", "billing/local", ".env"],
    &["dopbase", "export", "billing/local", "--stdout"],
    &[
      "dopbase",
      "token",
      "create",
      "billing/local",
      "--name",
      "deploy",
    ],
    &["dopbase", "token", "list", "billing/local"],
    &["dopbase", "token", "revoke", "tok_01"],
    &[
      "dopbase",
      "token",
      "personal",
      "create",
      "--name",
      "laptop-agent",
    ],
    &["dopbase", "token", "personal", "list"],
    &["dopbase", "token", "personal", "revoke", "ptk_01"],
    &["dopbase", "access"],
    &["dopbase", "audit", "list"],
    &["dopbase", "audit", "verify"],
    &["dopbase", "audit", "export"],
    &["dopbase", "run", "--", "true"],
    &["dopbase", "cache", "list"],
    &["dopbase", "cache", "clean"],
    &["dopbase", "admin", "reset-password", "admin@dopbase.com"],
    &["dopbase", "admin", "passcode", "root@dopbase.com"],
    &["dopbase", "admin", "factory-reset"],
    &["dopbase", "update"],
    &["dopbase", "backup"],
    &["dopbase", "restore", "backup.dop"],
  ];
  let mut covered = std::collections::BTreeSet::new();
  for args in cases {
    let matches = Cli::command().try_get_matches_from(*args).unwrap();
    <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap();
    let mut current = &matches;
    let mut path = Vec::new();
    while let Some((name, child)) = current.subcommand() {
      path.push(name);
      current = child;
    }
    assert!(
      covered.insert(path.join(" ")),
      "duplicate canonical command: {args:?}"
    );
  }
  let mut expected = std::collections::BTreeSet::new();
  leaves(&Cli::command(), "", &mut expected);
  assert_eq!(
    covered, expected,
    "update canonical cases when commands change"
  );
}

#[test]
fn no_web_ui_is_a_start_only_flag() {
  for (extra, expected) in [(vec![], false), (vec!["--no-web-ui"], true)] {
    let mut arguments = vec!["dopbase", "server", "start"];
    arguments.extend(extra);
    let cli = Cli::try_parse_from(arguments).unwrap();
    let Command::Server {
      command: ServerCommand::Start(args),
    } = cli.command
    else {
      panic!("expected server start");
    };
    assert_eq!(args.no_web_ui, expected);
  }
  for command in ["setup", "status"] {
    assert!(Cli::try_parse_from(["dopbase", "server", command, "--no-web-ui"]).is_err());
  }
  assert!(Cli::try_parse_from(["dopbase", "server", "setup", "--web", "--no-web-ui"]).is_err());
  let help = contextual_help(&["dopbase", "server", "start", "--help"]);
  assert!(help.contains("--no-web-ui"));
  assert!(help.contains("DOPBASE_WEB_UI"));
}

#[test]
fn file_flags_parse_and_refuse_combinations_that_make_no_sense() {
  let cli = Cli::try_parse_from([
    "dopbase",
    "secret",
    "set",
    "storefront/production",
    "TLS_CERT",
    "--file",
    "./server.pem",
  ])
  .unwrap();
  let Command::Secret {
    command: SecretCommand::Set { file, stdin, .. },
  } = cli.command
  else {
    panic!("expected secret set");
  };
  assert_eq!(file.as_deref(), Some(std::path::Path::new("./server.pem")));
  assert!(!stdin);

  let cli = Cli::try_parse_from([
    "dopbase",
    "secret",
    "get",
    "storefront/production",
    "TLS_CERT",
    "--reveal",
    "--output",
    "./server.pem",
    "--force",
    "--version",
    "3",
  ])
  .unwrap();
  let Command::Secret {
    command:
      SecretCommand::Get {
        output,
        force,
        reveal,
        version,
        ..
      },
  } = cli.command
  else {
    panic!("expected secret get");
  };
  assert_eq!(
    output.as_deref(),
    Some(std::path::Path::new("./server.pem"))
  );
  assert!(force && reveal);
  assert_eq!(version, Some(3));

  for arguments in [
    // A value comes from one place.
    vec!["secret", "set", "a/b", "KEY", "--file", "f", "--stdin"],
    vec!["secret", "set", "a/b", "KEY", "--generate", "--stdin"],
    vec![
      "secret",
      "set",
      "a/b",
      "KEY",
      "--generate=hex",
      "--file",
      "f",
    ],
    // Writing a file means revealing the value.
    vec!["secret", "get", "a/b", "KEY", "--output", "f"],
    // --force only means something with a file to overwrite.
    vec!["secret", "get", "a/b", "KEY", "--reveal", "--force"],
  ] {
    let error = Cli::try_parse_from(std::iter::once("dopbase").chain(arguments.iter().copied()))
      .err()
      .unwrap_or_else(|| panic!("{arguments:?} should be refused"));
    assert!(
      matches!(
        error.kind(),
        ErrorKind::ArgumentConflict | ErrorKind::MissingRequiredArgument
      ),
      "{arguments:?}: {error}"
    );
  }

  // --mount takes a list or repeats, like --only.
  for arguments in [
    vec!["run", "a/b", "--mount", "TLS_CERT,TLS_KEY", "--", "true"],
    vec![
      "run", "a/b", "--mount", "TLS_CERT", "--mount", "TLS_KEY", "--", "true",
    ],
  ] {
    let cli =
      Cli::try_parse_from(std::iter::once("dopbase").chain(arguments.iter().copied())).unwrap();
    let Command::Run(RunArgs { mount, .. }) = cli.command else {
      panic!("expected run");
    };
    assert_eq!(mount, ["TLS_CERT", "TLS_KEY"]);
  }
  assert!(Cli::try_parse_from(["dopbase", "run", "a/b", "--mount", "1BAD", "--", "true"]).is_err());
}

#[test]
fn rollback_reads_two_values_by_whether_the_second_is_a_version() {
  let target = |arguments: &[&str]| {
    let mut all = vec!["dopbase", "secret", "rollback"];
    all.extend_from_slice(arguments);
    match Cli::try_parse_from(all).unwrap().command {
      Command::Secret {
        command: SecretCommand::Rollback { target, .. },
      } => (target.environment, target.key, target.version),
      _ => panic!("expected secret rollback"),
    }
  };
  assert_eq!(target(&["API_KEY"]), (None, "API_KEY".into(), None));
  assert_eq!(target(&["API_KEY", "3"]), (None, "API_KEY".into(), Some(3)));
  assert_eq!(
    target(&["app/prod", "API_KEY"]),
    (Some("app/prod".into()), "API_KEY".into(), None)
  );
  assert_eq!(
    target(&["app/prod", "API_KEY", "3"]),
    (Some("app/prod".into()), "API_KEY".into(), Some(3))
  );
}

#[test]
fn secret_set_generate_reads_a_format_and_an_optional_size() {
  use app::{modules::secrets::model::GenerateSpec, utils::generator::GenerateFormat};
  let parsed = |extra: &[&str]| -> GenerateSpec {
    let mut argv = vec!["dopbase", "secret", "set", "a/b", "KEY"];
    argv.extend_from_slice(extra);
    let Command::Secret {
      command: SecretCommand::Set {
        generate: Some(spec),
        ..
      },
    } = Cli::try_parse_from(argv).unwrap().command
    else {
      panic!("expected secret set with --generate");
    };
    spec
  };
  let spec = parsed(&["--generate"]);
  assert_eq!((spec.format, spec.bytes), (GenerateFormat::Base62, 32));
  let spec = parsed(&["--generate=hex"]);
  assert_eq!((spec.format, spec.bytes), (GenerateFormat::Hex, 32));
  let spec = parsed(&["--generate=base64:16"]);
  assert_eq!((spec.format, spec.bytes), (GenerateFormat::Base64, 16));
  let spec = parsed(&["--generate=BASE64URL:1024"]);
  assert_eq!((spec.format, spec.bytes), (GenerateFormat::Base64url, 1024));
}

#[test]
fn secret_set_generate_refuses_unknown_formats_and_sizes() {
  for (value, reason) in [
    ("base32", "is not a format"),
    ("hex:15", "from 16 to 1024"),
    ("hex:1025", "from 16 to 1024"),
    ("hex:abc", "is not a number of bytes"),
    ("hex:", "is not a number of bytes"),
  ] {
    let error = Cli::try_parse_from([
      "dopbase",
      "secret",
      "set",
      "a/b",
      "KEY",
      &format!("--generate={value}"),
    ])
    .err()
    .unwrap_or_else(|| panic!("{value} should be refused"));
    assert_eq!(error.kind(), ErrorKind::ValueValidation, "{value}: {error}");
    assert!(error.to_string().contains(reason), "{value}: {error}");
  }
}

#[test]
fn secret_set_generate_before_the_environment_leaves_it_alone() {
  use app::utils::generator::GenerateFormat;
  let Command::Secret {
    command:
      SecretCommand::Set {
        environment,
        key,
        generate: Some(spec),
        ..
      },
  } = Cli::try_parse_from(["dopbase", "secret", "set", "--generate", "a/b", "KEY"])
    .unwrap()
    .command
  else {
    panic!("expected secret set with --generate");
  };
  assert_eq!(environment.as_deref(), Some("a/b"));
  assert_eq!(key, "KEY");
  assert_eq!((spec.format, spec.bytes), (GenerateFormat::Base62, 32));
}
