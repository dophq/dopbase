use clap::Subcommand;

pub(crate) const CONNECT_HELP: &str = "\
Examples:
  dopbase connect https://example.dopbase.dev
  dopbase connect https://example.dopbase.dev --yes
  dopbase connect 192.168.1.20:8840
  dopbase connect local
";
pub(crate) const STATUS_HELP: &str = "\
Examples:
  dopbase status
  dopbase status --json
";

/// For a bare `dopbase client`.
pub(crate) const CLIENT_REMOVED: &str = "\
The `dopbase client` commands moved to the top level.

Use `dopbase connect <SERVER>` to pick a server and `dopbase status` to see it.";
pub(crate) const CONNECT_REMOVED: &str = "\
`dopbase client connect` is now `dopbase connect`.

Run `dopbase connect <SERVER>`, or `dopbase connect local` for this machine's own server.

No server was saved.";
pub(crate) const STATUS_REMOVED: &str = "\
`dopbase client status` is now `dopbase status`.";

/// The old `dopbase client` subcommands. Each one prints what replaced it
/// and exits with 1, so an old script stops with a pointer, not a usage error.
#[derive(Subcommand, Debug)]
pub enum ClientCommand {
  #[command(about = "Removed: use dopbase connect", after_help = CONNECT_REMOVED)]
  Connect {
    /// Accepted and ignored, so the notice shows with or without it.
    #[arg(value_name = "SERVER", hide = true)]
    target: Option<String>,
  },
  #[command(about = "Removed: use dopbase status", after_help = STATUS_REMOVED)]
  Status,
}
