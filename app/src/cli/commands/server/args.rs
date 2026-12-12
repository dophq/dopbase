use clap::{Args, Subcommand};
use std::path::PathBuf;

/// For `server start --background` and the older `server up`.
pub(crate) const BACKGROUND_REMOVED: &str = "\
Dopbase no longer runs the server in the background.

Run `dopbase server start` in a terminal, or let Docker or systemd keep it running.

No server was started.";
/// For `server stop` and the older `server down`.
pub(crate) const STOP_REMOVED: &str = "\
`dopbase server stop` was removed with the background server.

Stop the server with Ctrl+C in its terminal, or with `docker stop` or `systemctl stop`.

No server was stopped.";
pub(crate) const RESTART_REMOVED: &str = "\
`dopbase server restart` was removed with the background server.

Stop the server, then run `dopbase server start` again. Docker and systemd have their own restart.

No server was restarted.";
pub(crate) const LOGS_REMOVED: &str = "\
`dopbase server logs` was removed with the background server.

The server writes its log to the terminal it runs in. Under Docker or systemd, read it with `docker logs` or `journalctl`.";

pub(crate) const HELP: &str = "\
Examples:
  dopbase server setup
  dopbase server start
  dopbase server start --port 9000
  dopbase server status
";

const START_HELP: &str = "\
Fresh instances use web setup. Set DOPBASE_ROOT_EMAIL to create root with a generated password shown once.
Initialized instances start normally and ignore DOPBASE_ROOT_EMAIL.
With the web UI disabled, supply a root email or run `dopbase server setup` first.
Pending factory resets require explicit setup.
The server runs until you stop it with Ctrl+C. To keep it running, use Docker or systemd.

Examples:
  dopbase server start
  dopbase server start --port 9000
  dopbase server start --no-web-ui
  dopbase server start --host 0.0.0.0 --public-url https://example.dopbase.dev
";
const STATUS_HELP: &str = "\
Examples:
  dopbase server status
  dopbase --data-dir /srv/dopbase server status
";

#[derive(Subcommand, Debug)]
pub enum ServerCommand {
  /// Initialize a local instance before starting the server.
  #[command(after_help = SETUP_HELP)]
  Setup(ServerSetupArgs),
  /// Run the server in this terminal. Press Ctrl+C to stop it.
  #[command(after_help = START_HELP)]
  Start(ServerStartArgs),
  /// Show whether the local server is running.
  #[command(after_help = STATUS_HELP)]
  Status,
  #[command(hide = true, about = "Removed: stop the server with Ctrl+C", after_help = STOP_REMOVED)]
  Stop(RemovedStopArgs),
  #[command(hide = true, about = "Removed: stop the server and start it again", after_help = RESTART_REMOVED)]
  Restart(RemovedStopArgs),
  #[command(hide = true, about = "Removed: the server logs to its terminal", after_help = LOGS_REMOVED)]
  Logs(RemovedLogsArgs),
  #[command(hide = true, about = "Removed: use server start", after_help = BACKGROUND_REMOVED)]
  Up(ServerLaunchArgs),
  #[command(hide = true, about = "Removed: stop the server with Ctrl+C", after_help = STOP_REMOVED)]
  Down(RemovedStopArgs),
}

/// The flags `server stop`, `restart` and `down` took. They are accepted
/// and ignored, so an old script gets the notice and not a usage error,
/// and a global flag after them, such as `--json`, still works.
#[derive(Args, Debug, Default)]
pub struct RemovedStopArgs {
  #[arg(long, hide = true, value_name = "SECONDS")]
  pub timeout: Option<u64>,
}

/// The flags `server logs` took, accepted and ignored like
/// [`RemovedStopArgs`].
#[derive(Args, Debug, Default)]
pub struct RemovedLogsArgs {
  #[arg(long, hide = true, value_name = "COUNT")]
  pub lines: Option<usize>,
  #[arg(long, hide = true)]
  pub clean: bool,
  #[arg(short = 'w', long, hide = true)]
  pub watch: bool,
}

#[derive(Args, Debug, Default)]
pub struct ServerStartArgs {
  #[command(flatten)]
  pub launch: ServerLaunchArgs,
  /// Disable the web UI for this run, overriding server.toml or DOPBASE_WEB_UI.
  #[arg(long)]
  pub no_web_ui: bool,
  /// Removed. Kept so an old command line gets a notice, not a usage error.
  #[arg(short = 'b', long, hide = true)]
  pub background: bool,
}

#[derive(Args, Clone, Debug, Default)]
pub struct ServerLaunchArgs {
  /// Server config file to load (default: server.toml in the data dir).
  #[arg(long, value_name = "FILE")]
  pub config: Option<PathBuf>,
  /// Port to listen on (default: 8840).
  #[arg(long, value_name = "PORT")]
  pub port: Option<u16>,
  /// Network interface to bind, e.g. 127.0.0.1 (default) or 0.0.0.0 to expose
  /// the server. Without --public-url, remote binds show SERVER_HOST.
  #[arg(long, value_name = "HOST")]
  pub host: Option<String>,
  /// Public URL clients use to reach this server (banners, generated links).
  /// Recommended for network binds, reverse proxies, and HTTPS.
  #[arg(long, value_name = "URL")]
  pub public_url: Option<String>,
  /// Seconds to wait for in-flight requests during shutdown.
  #[arg(long, value_name = "SECONDS")]
  pub shutdown_grace_seconds: Option<u64>,
  /// Enable Swagger UI at /api/docs. Off by default.
  #[arg(long, overrides_with = "no_docs")]
  pub docs: bool,
  /// Disable the API documentation for this run, overriding server.toml or DOPBASE_DOCS.
  #[arg(long, overrides_with = "docs")]
  pub no_docs: bool,
  /// Read the server master key from this file.
  #[arg(long, value_name = "FILE")]
  pub master_key_file: Option<PathBuf>,
}

impl ServerLaunchArgs {
  /// Fold the `--docs`/`--no-docs` pair into a single tri-state value
  /// (last flag on the command line wins).
  pub fn docs(&self) -> Option<bool> {
    if self.docs {
      Some(true)
    } else if self.no_docs {
      Some(false)
    } else {
      None
    }
  }
}

const SETUP_HELP: &str = "\
Examples:
  dopbase server setup
  dopbase server setup --email admin@dopbase.com
  dopbase --data-dir /srv/dopbase --json server setup --email admin@dopbase.com
  dopbase server setup --web
  dopbase server setup --web --port 9000
  dopbase server setup --web --email admin@dopbase.com
  DOPBASE_ROOT_EMAIL=admin@dopbase.com dopbase server setup

CLI setup creates the root account and exits without starting a server.
--email or DOPBASE_ROOT_EMAIL generates a password and prints it once in CLI mode.
--email overrides DOPBASE_ROOT_EMAIL. Empty environment values use guided setup.
Save the generated password before closing the terminal.
--web enables the web UI for this run, even when web_ui or DOPBASE_WEB_UI is false.
The setup server keeps running until you stop it with Ctrl+C.
An email supplied with --web prefills the form through the printed setup link.
Use the same --data-dir and --config options when starting the instance.
";

#[derive(Args, Debug, Default)]
pub struct ServerSetupArgs {
  /// Use the existing web setup flow in this terminal.
  #[arg(long)]
  pub web: bool,
  /// Root email; generates a password in CLI mode or prefills web setup.
  /// Defaults to DOPBASE_ROOT_EMAIL when set.
  #[arg(long, value_name = "EMAIL")]
  pub email: Option<String>,
  #[command(flatten)]
  pub launch: ServerLaunchArgs,
}
