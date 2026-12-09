use std::path::PathBuf;

use clap::{ArgMatches, Args, Command, FromArgMatches, Subcommand, error::ErrorKind};

use crate::constants::help::ENVIRONMENT_ARG_HELP;
use crate::modules::secrets::model::GenerateSpec;
use crate::utils::generator::{DEFAULT_GENERATE_BYTES, GENERATE_BYTES, GenerateFormat};

#[derive(Subcommand, Debug)]
pub enum SecretCommand {
  /// List secret keys in an environment (values are never shown).
  #[command(after_help = LIST_HELP)]
  List {
    #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
    environment: Option<String>,
  },
  /// Set a secret through a masked prompt, from standard input, from a file,
  /// or to a random value the server makes.
  #[command(after_help = SET_HELP, allow_missing_positional = true)]
  Set {
    #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
    environment: Option<String>,
    /// Secret key name.
    key: String,
    /// Read until EOF. In a terminal, finish with Ctrl+D (Ctrl+Z then Enter on Windows).
    #[arg(long)]
    stdin: bool,
    /// Store this file. A binary file is base64-encoded for you.
    #[arg(long, value_name = "PATH", conflicts_with = "stdin")]
    file: Option<PathBuf>,
    /// Have the server make a random value: base62, hex, base64 or base64url,
    /// with :BYTES of entropy from 16 to 1024. Defaults to base62:32. The
    /// value is never printed; use `secret get --reveal` to read it.
    // The format needs `=`, so `--generate ENV KEY` keeps ENV as the
    // environment instead of reading it as a format.
    #[arg(
      long,
      value_name = "FORMAT[:BYTES]",
      num_args = 0..=1,
      require_equals = true,
      default_missing_value = "base62",
      value_parser = parse_generate,
      conflicts_with_all = ["stdin", "file"]
    )]
    generate: Option<GenerateSpec>,
  },
  /// Show secret metadata, or print its value with --reveal.
  #[command(after_help = GET_HELP, allow_missing_positional = true)]
  Get {
    #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
    environment: Option<String>,
    /// Secret key name.
    key: String,
    /// Print the actual value. With a saved login you confirm your password
    /// first. A personal token with read on the environment prints it
    /// without a prompt.
    #[arg(long)]
    reveal: bool,
    /// Write the value to this file instead of printing it. A file secret
    /// comes back as the original file.
    #[arg(long, value_name = "PATH", requires = "reveal")]
    output: Option<PathBuf>,
    /// Overwrite the output file if it already exists.
    #[arg(long, requires = "output")]
    force: bool,
    /// Show an earlier version instead of the current one.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(i64).range(1..))]
    version: Option<i64>,
  },
  /// List the stored versions of a secret, newest first (values are never shown).
  #[command(after_help = HISTORY_HELP, allow_missing_positional = true)]
  History {
    #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
    environment: Option<String>,
    /// Secret key name.
    key: String,
    /// Versions per page, 1 to 200.
    #[arg(long, value_name = "N", default_value_t = HISTORY_LIMIT, value_parser = clap::value_parser!(u32).range(1..=200))]
    limit: u32,
    /// Show only versions older than this one (for the next page).
    #[arg(long, value_name = "VERSION", value_parser = clap::value_parser!(i64).range(1..))]
    before: Option<i64>,
  },
  /// Restore an earlier value of a secret by saving it as a new version.
  ///
  /// Without VERSION, pick one from a list. Shows the current and chosen
  /// versions and asks for confirmation unless --yes is passed.
  #[command(
    after_help = ROLLBACK_HELP,
    override_usage = "dopbase secret rollback [OPTIONS] [ENVIRONMENT_REF] <KEY> [VERSION]"
  )]
  Rollback {
    #[command(flatten)]
    target: RollbackTarget,
    /// Skip the confirmation prompt (for automation). Requires VERSION.
    #[arg(long)]
    yes: bool,
  },
  /// Delete a secret from an environment.
  ///
  /// Asks for confirmation unless --yes is passed.
  #[command(after_help = DELETE_HELP, allow_missing_positional = true)]
  Delete {
    #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
    environment: Option<String>,
    /// Secret key name.
    key: String,
    /// Skip the confirmation prompt (for automation).
    #[arg(long)]
    yes: bool,
  },
}

impl SecretCommand {
  /// The environment argument, which every secret command has.
  pub(crate) fn environment_mut(&mut self) -> &mut Option<String> {
    match self {
      Self::List { environment }
      | Self::Set { environment, .. }
      | Self::Get { environment, .. }
      | Self::History { environment, .. }
      | Self::Delete { environment, .. } => environment,
      Self::Rollback { target, .. } => &mut target.environment,
    }
  }

  pub(crate) fn has_environment(&self) -> bool {
    match self {
      Self::List { environment }
      | Self::Set { environment, .. }
      | Self::Get { environment, .. }
      | Self::History { environment, .. }
      | Self::Delete { environment, .. } => environment.is_some(),
      Self::Rollback { target, .. } => target.environment.is_some(),
    }
  }

  /// The secret key, for the commands that take one.
  pub(crate) fn key(&self) -> Option<&str> {
    match self {
      Self::List { .. } => None,
      Self::Set { key, .. }
      | Self::Get { key, .. }
      | Self::History { key, .. }
      | Self::Delete { key, .. } => Some(key),
      Self::Rollback { target, .. } => Some(&target.key),
    }
  }
}

/// What `secret rollback` acts on. Clap can only leave out an optional
/// positional just before the last one, so `[ENVIRONMENT_REF] <KEY>
/// [VERSION]` is read as up to three values from the left and sorted here.
/// Two values can be `ENVIRONMENT_REF KEY` or `KEY VERSION`: a key never
/// starts with a digit and a version is only digits, so the second decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollbackTarget {
  pub environment: Option<String>,
  pub key: String,
  pub version: Option<i64>,
}

/// The values as clap reads them, from the left, before
/// [`RollbackTarget`] sorts them. The names are the ones help shows.
#[derive(Args)]
struct RollbackArguments {
  #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
  first: Option<String>,
  /// Secret key name.
  #[arg(value_name = "KEY")]
  second: Option<String>,
  /// The version whose value becomes current again.
  #[arg(value_name = "VERSION")]
  third: Option<String>,
}

impl RollbackTarget {
  fn from_arguments(arguments: RollbackArguments) -> Result<Self, clap::Error> {
    let RollbackArguments {
      first,
      second,
      third,
    } = arguments;
    let (environment, key, version) = match (first, second, third) {
      (Some(key), None, None) => (None, key, None),
      (Some(key), Some(version), None) if is_version(&version) => (None, key, Some(version)),
      (Some(environment), Some(key), version) => (Some(environment), key, version),
      _ => {
        return Err(clap::Error::raw(
          ErrorKind::MissingRequiredArgument,
          "the following required arguments were not provided: <KEY>\n",
        ));
      }
    };
    Ok(Self {
      environment,
      key,
      version: version.as_deref().map(parse_version).transpose()?,
    })
  }
}

fn is_version(value: &str) -> bool {
  !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_version(value: &str) -> Result<i64, clap::Error> {
  value
    .parse::<i64>()
    .ok()
    .filter(|version| *version >= 1)
    .ok_or_else(|| {
      clap::Error::raw(
        ErrorKind::ValueValidation,
        format!(
          "invalid value '{value}' for '[VERSION]': expected a version number of 1 or more\n"
        ),
      )
    })
}

impl FromArgMatches for RollbackTarget {
  fn from_arg_matches(matches: &ArgMatches) -> Result<Self, clap::Error> {
    Self::from_arguments(RollbackArguments::from_arg_matches(matches)?)
  }

  fn update_from_arg_matches(
    &mut self,
    matches: &ArgMatches,
  ) -> Result<(), clap::Error> {
    *self = Self::from_arg_matches(matches)?;
    Ok(())
  }
}

impl Args for RollbackTarget {
  fn augment_args(command: Command) -> Command {
    RollbackArguments::augment_args(command)
  }

  fn augment_args_for_update(command: Command) -> Command {
    RollbackArguments::augment_args_for_update(command)
  }
}

pub(crate) const HELP: &str = "\
Examples:
  dopbase secret list payment-service/production
  dopbase secret set payment-service/production API_KEY
  dopbase secret set payment-service/production TLS_CERT --file ./server.pem
  dopbase secret get payment-service/production API_KEY
  dopbase secret get payment-service/production API_KEY --reveal
  dopbase secret get payment-service/production TLS_CERT --reveal --output ./server.pem
  dopbase secret delete payment-service/production API_KEY
  dopbase secret history payment-service/production API_KEY
  dopbase secret rollback payment-service/production API_KEY

Use PROJECT_REF/ENVIRONMENT_NAME for readable references. PROJECT_REF can be a
project ID or name. Immutable environment IDs such as env_482731 also work.
";
const LIST_HELP: &str = "\
Examples:
  dopbase secret list payment-service/production
  dopbase secret list env_482731

Run `dopbase env list` to find an environment.
";
const SET_HELP: &str = "\
Examples:
  dopbase secret set payment-service/production API_KEY
  dopbase secret set payment-service/production API_KEY --stdin
  printf '%s' \"$API_KEY\" | dopbase secret set payment-service/production API_KEY --stdin
  dopbase secret set payment-service/production TLS_CERT --file ./server.pem
  dopbase secret set payment-service/production ANDROID_KEYSTORE --file ./release.jks
  dopbase secret set payment-service/production SESSION_SECRET --generate
  dopbase secret set payment-service/production WEBHOOK_SECRET --generate=hex
  dopbase secret set payment-service/production PAYLOAD_KEY --generate=base64:32

Without --stdin, Dopbase uses a masked prompt and displays * for each character.

With --file, Dopbase stores the file and remembers its name, in lower case
with spaces turned into -. A text file is stored as it is. A binary file is stored as base64 text. A text file can be up
to 64 KB and a binary file up to 48 KB.

With --generate, the server makes the value and never sends it back. Give
a format after =, as in --generate=hex. These match the kinds in the Admin UI:

  Token            base62:32      43 letters and digits
  URL-safe token   base64url:32   43 characters
  Hex              hex:32         64 characters
  AES-256 key      base64:32      44 characters, decodes to 32 bytes
  AES-128 key      base64:16      24 characters, decodes to 16 bytes

With --stdin, Dopbase reads the value until EOF. In a terminal, paste or type
the value, then press Ctrl+D. On Windows, press Ctrl+Z, then Enter. Piped input
is read exactly as supplied.
";
pub(crate) const HISTORY_LIMIT: u32 = 50;
const GET_HELP: &str = "\
Examples:
  dopbase secret get payment-service/production API_KEY
  dopbase secret get payment-service/production API_KEY --reveal
  dopbase secret get payment-service/production API_KEY --version 3 --reveal
  dopbase secret get payment-service/production TLS_CERT --reveal --output ./server.pem
  dopbase secret get payment-service/production ANDROID_KEYSTORE --reveal --output ./release.jks --force

With --output, Dopbase writes the value to a file only you can read. A file
secret comes back as the original file, and a binary file is decoded first.
An existing file is kept unless you pass --force.
";
const HISTORY_HELP: &str = "\
Examples:
  dopbase secret history payment-service/production API_KEY
  dopbase secret history payment-service/production API_KEY --limit 10
  dopbase secret history payment-service/production API_KEY --before 41

STATUS is `current` for the value in use, `available` for versions you can
roll back to, and `expired` once retention has removed the value. When more
versions exist, the command for the next page is printed to standard error.
With --json, the API page is printed unchanged.
";
const ROLLBACK_HELP: &str = "\
Examples:
  dopbase secret rollback payment-service/production API_KEY
  dopbase secret rollback payment-service/production API_KEY 3
  dopbase secret rollback payment-service/production API_KEY 3 --yes

The value of the chosen version is saved as a new version. History is never
changed, so a rollback can itself be rolled back. Running `dopbase run`
processes keep the old value until they restart.
";
const DELETE_HELP: &str = "\
Examples:
  dopbase secret delete payment-service/production API_KEY
  dopbase secret delete payment-service/production API_KEY --yes
";

/// `FORMAT` or `FORMAT:BYTES` for --generate. A format without a size gets
/// the server's default of 32 bytes.
fn parse_generate(value: &str) -> Result<GenerateSpec, String> {
  let (name, bytes) = match value.split_once(':') {
    Some((name, bytes)) => (
      name,
      bytes
        .parse::<u32>()
        .map_err(|_| format!("{bytes:?} is not a number of bytes"))?,
    ),
    None => (value, DEFAULT_GENERATE_BYTES),
  };
  let format = match name.to_ascii_lowercase().as_str() {
    "base62" => GenerateFormat::Base62,
    "hex" => GenerateFormat::Hex,
    "base64" => GenerateFormat::Base64,
    "base64url" => GenerateFormat::Base64url,
    _ => {
      return Err(format!(
        "{name:?} is not a format; use base62, hex, base64 or base64url"
      ));
    }
  };
  if !GENERATE_BYTES.contains(&bytes) {
    return Err(format!(
      "bytes must be from {} to {}",
      GENERATE_BYTES.start(),
      GENERATE_BYTES.end()
    ));
  }
  Ok(GenerateSpec { format, bytes })
}
