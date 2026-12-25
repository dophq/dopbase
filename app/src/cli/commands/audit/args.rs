use std::path::PathBuf;

use clap::{ArgMatches, Args, Command, FromArgMatches, Subcommand, error::ErrorKind};

#[derive(Subcommand, Debug)]
pub enum AuditCommand {
  /// Show one page of audit events, newest first.
  #[command(after_help = LIST_HELP)]
  List {
    #[command(flatten)]
    filters: AuditFilters,

    /// Events per page, from 1 to 200.
    #[arg(
      long,
      value_name = "N",
      default_value_t = 50,
      value_parser = clap::value_parser!(u32).range(1..=200)
    )]
    limit: u32,

    /// Continue from the cursor a previous page printed.
    #[arg(long, value_name = "CURSOR")]
    cursor: Option<String>,
  },

  /// Recompute the audit log's hash chain and report the first inconsistency.
  ///
  /// Exits with code 0 when the chain is intact and 2 when it is broken.
  #[command(after_help = VERIFY_HELP)]
  Verify {
    /// Also check the log against a head saved earlier, as SEQ:HASH.
    #[arg(long, value_name = "SEQ:HASH", value_parser = parse_anchor)]
    anchor: Option<(i64, String)>,
  },

  /// Stream audit records as JSON lines to standard output or a file.
  #[command(after_help = EXPORT_HELP)]
  Export {
    #[command(flatten)]
    file: ExportFile,

    #[command(flatten)]
    filters: AuditFilters,

    /// Stop after this many records.
    #[arg(long, value_name = "N")]
    limit: Option<u64>,
  },
}

/// The file `audit export` writes, or standard output without one.
///
/// Clap's `requires` would report `--force` alone as a missing argument, and
/// the CLI answers those with the help page on standard output. That page
/// would land in the file an export is redirected to.
#[derive(Debug, PartialEq, Eq)]
pub struct ExportFile {
  pub output: Option<PathBuf>,
  pub force: bool,
}

#[derive(Args)]
struct ExportFileArguments {
  /// Write the export to a file instead of standard output.
  #[arg(short, long, value_name = "FILE")]
  output: Option<PathBuf>,

  /// Overwrite the output file if it already exists.
  #[arg(long)]
  force: bool,
}

impl FromArgMatches for ExportFile {
  fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
    let ExportFileArguments { output, force } = ExportFileArguments::from_arg_matches(matches)?;
    if force && output.is_none() {
      // Without its own usage line, the error shows the one for `dopbase`.
      return Err(
        Command::new("dopbase")
          .override_usage("dopbase audit export --output <FILE> --force")
          .error(ErrorKind::ArgumentConflict, "--force needs --output <FILE>"),
      );
    }
    Ok(Self { output, force })
  }

  fn update_from_arg_matches(
    &mut self,
    matches: &ArgMatches,
  ) -> Result<(), clap::Error> {
    *self = Self::from_arg_matches(matches)?;
    Ok(())
  }
}

impl Args for ExportFile {
  fn augment_args(command: Command) -> Command {
    ExportFileArguments::augment_args(command)
  }

  fn augment_args_for_update(command: Command) -> Command {
    ExportFileArguments::augment_args_for_update(command)
  }
}

/// Filters shared by `audit list` and `audit export`. Names are resolved
/// to IDs before the audit request is sent.
#[derive(Args, Debug, Default)]
pub struct AuditFilters {
  /// Only records with this action, for example secret.updated.
  #[arg(long, value_name = "ACTION")]
  pub action: Option<String>,

  /// Only records for this project (name or ID).
  #[arg(long, value_name = "PROJECT_REF")]
  pub project: Option<String>,

  /// Only records for this environment (PROJECT/NAME or environment ID).
  #[arg(long = "env", alias = "environment", value_name = "ENVIRONMENT_REF")]
  pub environment: Option<String>,

  /// Only records for this actor (email or actor ID).
  #[arg(long, value_name = "ACTOR")]
  pub actor: Option<String>,
}

/// Parses an anchor such as `42:9f86d0…`: a positive sequence number and
/// the 64-character hex hash an earlier verification reported for it.
fn parse_anchor(value: &str) -> Result<(i64, String), String> {
  let (seq, hash) = value
    .split_once(':')
    .ok_or("expected SEQ:HASH, for example 42:9f86d081884c7d65…")?;
  let seq = seq
    .parse::<i64>()
    .ok()
    .filter(|seq| *seq > 0)
    .ok_or("the sequence number must be a positive integer")?;
  if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
    return Err("the hash must be the 64-character hex value verify reported".into());
  }
  Ok((seq, hash.to_ascii_lowercase()))
}

pub(crate) const HELP: &str = "\
Examples:
  dopbase audit list
  dopbase audit verify
  dopbase audit export --output audit-2026-10-17.jsonl
  dopbase --json audit verify

The audit log is a hash chain: every record stores the hash of the record
before it, so a record that was modified, removed, or inserted after the
fact stands out. Administrators can also review events in the UI.
";
const LIST_HELP: &str = "\
Examples:
  dopbase audit list
  dopbase audit list --project storefront --env storefront/production
  dopbase audit list --action secret.updated --actor admin@dopbase.com --limit 100
  dopbase --json audit list --cursor <CURSOR>

Requires an administrator account. Events are shown newest first. When more
events match, the command for the next page is printed to standard error
with the same filters, so the table on standard output stays clean for
pipes. --json prints the API page unchanged, including nextCursor.

Metadata is left out of the table; use --json to see it. No secret values
are read or printed. To save every matching event, use dopbase audit export.
";
const VERIFY_HELP: &str = "\
Examples:
  dopbase audit verify
  dopbase --json audit verify
  dopbase audit verify --anchor 42:<HEAD_HASH>

Requires an administrator account. Verification walks the records in
sequence order and stops at the first break, reporting how many records
were checked before it. No secret values are read or printed.

The chain alone cannot tell a fully rewritten log, or one whose newest
records were deleted, from an honest one. Save the head sequence and hash
somewhere outside this server, then pass them to --anchor later: the check
fails if that record changed or no longer exists.
";
const EXPORT_HELP: &str = "\
Examples:
  dopbase audit export --output audit.jsonl
  dopbase audit export --action secret.updated --limit 500
  dopbase audit export --project production | jq 'select(.resourceType==\"secret\")'

Requires an administrator account. Each line is one JSON object exactly as
the audit list API returns it, including the chain fields seq, prevHash and
recordHash, so an exported copy can be checked and anchored outside Dopbase.
The whole record set is exported unless a filter or --limit applies, and no
secret values are read or printed. With --output the file is written
atomically with owner-only permissions, and --json reports the count as an
object instead of printing a summary line.
";
