use clap::{ArgAction, Parser, Subcommand, error::ErrorKind};
use std::{
  ffi::{OsStr, OsString},
  io::{self, Write},
  path::PathBuf,
};

use crate::{
  cli::{
    commands::{
      access, admin, audit, auth, backup, cache, client, environment, export, import, init,
      project, restore, run, secret, server, token, update,
    },
    failure,
  },
  constants::{errors::CLI_USAGE, help::*},
};

pub use access::AccessArgs;
pub use admin::AdminCommand;
pub use audit::{AuditCommand, AuditFilters};
pub use auth::LoginArgs;
pub use backup::BackupArgs;
pub use cache::CacheCommand;
pub use client::ClientCommand;
pub use environment::EnvCommand;
pub use export::ExportArgs;
pub use import::ImportArgs;
pub use init::InitArgs;
pub use project::ProjectCommand;
pub use restore::RestoreArgs;
pub use run::RunArgs;
pub use secret::SecretCommand;
pub use server::{ServerCommand, ServerLaunchArgs, ServerSetupArgs, ServerStartArgs};
pub use token::TokenCommand;

#[derive(Parser, Debug)]
// `bin_name` keeps help reading `dopbase`, not `dopbase.exe`, on Windows.
#[command(
  name = "dopbase",
  bin_name = "dopbase",
  version,
  disable_version_flag = true,
  about = "Secrets management in one binary",
  long_about = "Dopbase keeps application secrets in one binary: run a server, store \
secrets per project and environment, and inject them into any command with `run`.",
  after_help = AFTER_HELP
)]
pub struct Cli {
  /// Print the installed Dopbase version.
  #[arg(
    short = 'v',
    visible_short_alias = 'V',
    long = "version",
    action = ArgAction::Version
  )]
  version: Option<bool>,
  /// Server for this invocation, overriding the saved server and
  /// DOPBASE_SERVER. This does not apply to local server commands.
  #[arg(long, global = true, value_name = "SERVER")]
  pub server: Option<String>,
  /// Directory for Dopbase state and configuration.
  #[arg(long, global = true, value_name = "DIR")]
  pub data_dir: Option<PathBuf>,
  /// Print machine-readable JSON instead of human-readable output, where supported.
  #[arg(long, global = true)]
  pub json: bool,
  #[command(subcommand)]
  pub command: Command,
}

impl Cli {
  /// Whether this is `server setup` or `server start`, the commands that
  /// report errors. Client commands run on people's own machines and never
  /// do.
  pub fn runs_server(&self) -> bool {
    matches!(
      self.command,
      Command::Server {
        command: ServerCommand::Setup(_) | ServerCommand::Start(_)
      }
    )
  }

  /// Parse CLI arguments, showing the active command's help when required
  /// input is missing.
  pub fn try_parse_with_help_from<I, T>(arguments: I) -> Result<Self, clap::Error>
  where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
  {
    let mut arguments = arguments.into_iter().map(Into::into).collect::<Vec<_>>();
    match Self::try_parse_from(arguments.clone()) {
      Err(error)
        if matches!(
          error.kind(),
          ErrorKind::MissingRequiredArgument | ErrorKind::MissingSubcommand
        ) =>
      {
        let help_position = arguments
          .iter()
          .position(|argument| argument == OsStr::new("--"))
          .unwrap_or(arguments.len());
        arguments.insert(help_position, OsString::from("--help"));
        Self::try_parse_from(arguments)
      }
      result => result,
    }
  }

  pub fn parse_with_help() -> Self {
    let arguments = std::env::args_os().collect::<Vec<_>>();
    match Self::try_parse_from(arguments.clone()).and_then(Self::checked) {
      Ok(cli) => cli,
      Err(error) if error.kind() == ErrorKind::DisplayVersion => Self::exit_with_version(),
      // Help the user asked for exits with 0 and stays text.
      Err(error) if error.exit_code() != 0 && asks_for_json(&arguments) => {
        failure::print_json(failure::single(CLI_USAGE, usage_message(&error)));
        std::process::exit(error.exit_code())
      }
      Err(error)
        if matches!(
          error.kind(),
          ErrorKind::MissingRequiredArgument | ErrorKind::MissingSubcommand
        ) =>
      {
        let exit_code = error.exit_code();
        let help = Self::try_parse_with_help_from(arguments).unwrap_err();
        help
          .print()
          .unwrap_or_else(|write_error| clap::Error::raw(ErrorKind::Io, write_error).exit());
        std::process::exit(exit_code)
      }
      Err(error) => error.exit(),
    }
  }

  /// Applies the rules between arguments that clap can't report well.
  fn checked(self) -> Result<Self, clap::Error> {
    if let Command::Audit { command } = &self.command {
      command.check()?;
    }
    Ok(self)
  }

  fn exit_with_version() -> ! {
    let mut stdout = io::stdout().lock();
    if let Err(write_error) = writeln!(stdout, "v{}", env!("CARGO_PKG_VERSION")) {
      clap::Error::raw(ErrorKind::Io, write_error).exit();
    }
    drop(stdout);
    std::process::exit(0)
  }
}

/// Whether `--json` is among the arguments, for errors that stop clap before
/// it can say so. After `--`, it belongs to the command `run` starts.
fn asks_for_json(arguments: &[OsString]) -> bool {
  arguments
    .iter()
    .take_while(|argument| *argument != "--")
    .any(|argument| argument == "--json")
}

/// Clap's message without the `error:` label and the closing `--help` line.
fn usage_message(error: &clap::Error) -> String {
  // Clap's whole message is the help page here.
  if error.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
    return "a subcommand is required. Add --help to list them".into();
  }
  let text = error.to_string();
  let text = text.strip_prefix("error: ").unwrap_or(&text);
  text
    .trim_end()
    .trim_end_matches("For more information, try '--help'.")
    .trim_end()
    .to_owned()
}

#[derive(Subcommand, Debug)]
pub enum Command {
  /// Set up, start and inspect a local Dopbase server.
  #[command(after_help = server::HELP)]
  Server {
    #[command(subcommand)]
    command: ServerCommand,
  },
  /// Save the server this CLI talks to, or `local` for this machine's own.
  ///
  /// Domains must include http:// or https://. Bare IP addresses use HTTP.
  /// The `local` alias selects this machine's own instance at its public URL
  /// (http://localhost:8840 by default), even while that server is stopped.
  /// Without a saved server, commands use http://localhost:8840. Switching
  /// servers clears the default project and environment, and asks for
  /// confirmation unless --yes is passed. Logins are kept per server, so
  /// switching back needs no new login.
  #[command(after_help = client::CONNECT_HELP)]
  Connect {
    /// Server address or bare IP to save, or `local` for this machine's own
    /// instance.
    #[arg(value_name = "SERVER")]
    target: String,
    /// Switch servers without asking. Scripts and CI need it, since the
    /// question needs a terminal.
    #[arg(long)]
    yes: bool,
  },
  /// Show the active server, connection state, login, and default environment.
  #[command(after_help = client::STATUS_HELP)]
  Status,
  /// Authenticate with the active server.
  #[command(after_help = auth::LOGIN_HELP)]
  Login(LoginArgs),
  /// End the saved login on the server that issued it and remove it.
  #[command(after_help = auth::LOGOUT_HELP)]
  Logout,
  #[command(hide = true, about = "Removed: use dopbase connect or dopbase status", after_help = client::CLIENT_REMOVED)]
  Client {
    #[command(subcommand)]
    command: Option<ClientCommand>,
  },
  /// Link this folder to an environment, creating the project if needed.
  #[command(after_help = init::HELP)]
  Init(InitArgs),
  /// Manage projects (create, list, show, rename, delete).
  #[command(after_help = project::HELP)]
  Project {
    #[command(subcommand)]
    command: ProjectCommand,
  },
  /// Manage environments inside a project (create, clone, edit, list, rename, delete).
  #[command(after_help = environment::HELP)]
  Env {
    #[command(subcommand)]
    command: EnvCommand,
  },
  /// Manage secrets in an environment (list, set, get, delete, history, rollback).
  #[command(after_help = secret::HELP)]
  Secret {
    #[command(subcommand)]
    command: SecretCommand,
  },
  /// Bulk-import secrets into an environment from a dotenv, JSON, YAML, or TOML source.
  ///
  /// Keys in the file are added, or updated when their value differs. Keys
  /// the file leaves out stay as they are unless --replace is passed. Use
  /// --dry-run to preview the result without changing anything.
  #[command(after_help = import::HELP)]
  Import(ImportArgs),
  /// Export secrets as dotenv, JSON, YAML, TOML, shell, or a Docker env file.
  ///
  /// Requires --output <FILE> or --stdout. --force overwrites an existing
  /// file. With a saved login, every export asks you to confirm your
  /// password in a terminal. A runner token exports its own environment
  /// without a prompt, and so does a personal token with read on the
  /// environment.
  #[command(after_help = export::HELP)]
  Export(ExportArgs),
  /// Manage runner tokens for an environment, and your personal tokens.
  #[command(after_help = token::HELP)]
  Token {
    #[command(subcommand)]
    command: TokenCommand,
  },
  /// Show what you, or the personal token in DOPBASE_TOKEN, can reach.
  #[command(after_help = access::HELP)]
  Access(AccessArgs),
  /// List, export and verify the audit log (administrator only).
  ///
  /// The audit log is a hash chain: each record stores the hash of the one
  /// before it. Verification recomputes every hash in order and reports the
  /// first record that was modified, removed, or inserted after the fact.
  #[command(after_help = audit::HELP)]
  Audit {
    #[command(subcommand)]
    command: AuditCommand,
  },
  /// Run a command with an environment's secrets injected as env vars.
  ///
  /// Falls back to DOPBASE_ENV, then the active server's saved default, when
  /// no environment argument is given. A runner token needs neither: it
  /// always runs its own environment. Secret values are passed to the child
  /// process only and are never printed. A successful fetch refreshes an
  /// encrypted local cache. If the server is unavailable, the last cache for
  /// the same server, environment, and credential is used. The command goes
  /// after `--`, or in one string with `--command`.
  #[command(after_help = run::HELP)]
  Run(RunArgs),
  /// Inspect and clean the encrypted runtime cache for the active server.
  #[command(after_help = cache::HELP)]
  Cache {
    #[command(subcommand)]
    command: CacheCommand,
  },
  /// Offline server administration.
  #[command(after_help = admin::HELP)]
  Admin {
    #[command(subcommand)]
    command: AdminCommand,
  },
  /// Check GitHub for a newer Dopbase release (informational only).
  #[command(after_help = update::HELP)]
  Update,
  /// Create an encrypted backup snapshot of the Dopbase instance.
  ///
  /// Backs up projects, environments, secrets, runner tokens, and admin
  /// accounts into an XChaCha20-Poly1305 encrypted .dop archive. Without [name],
  /// a timestamped name is generated automatically. Stored on the server by
  /// default. Specify -o/--output to also download and save locally.
  #[command(after_help = backup::HELP)]
  Backup(BackupArgs),
  /// Restore the instance from an encrypted .dop backup file.
  ///
  /// Restores all projects, environments, secrets, runner tokens, and admin
  /// accounts from the specified backup. If the server is uninitialized,
  /// completes bootstrap restoration. If already initialized, requires
  /// confirmation and administrator credentials.
  #[command(after_help = restore::HELP)]
  Restore(RestoreArgs),
}
