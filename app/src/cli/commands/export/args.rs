use std::path::PathBuf;

use clap::Args;

use crate::cli::{commands::parse_key, secret_format::ExportFormat};
use crate::constants::help::ENVIRONMENT_ARG_HELP;

#[derive(Args, Debug)]
pub struct ExportArgs {
  #[arg(value_name = "ENVIRONMENT_REF", help = ENVIRONMENT_ARG_HELP)]
  pub environment: Option<String>,
  /// File to write. The format is inferred from its filename by default.
  #[arg(
    short,
    long,
    value_name = "FILE",
    conflicts_with = "stdout",
    required_unless_present = "stdout"
  )]
  pub output: Option<PathBuf>,
  /// Print plaintext secrets to stdout. Defaults to dotenv format.
  #[arg(long, conflicts_with = "output", required_unless_present = "output")]
  pub stdout: bool,
  /// Output format. Overrides filename inference.
  #[arg(long, value_enum)]
  pub format: Option<ExportFormat>,
  /// Overwrite the output file if it already exists.
  // `requires = "output"` does nothing here: clap skips it when `--stdout`,
  // which conflicts with `--output`, is given.
  #[arg(long, conflicts_with = "stdout")]
  pub force: bool,
  /// Write values as stored, with `${KEY}` references left in place.
  #[arg(long)]
  pub raw: bool,
  /// Export only these secrets. Repeat the flag or separate keys with commas.
  #[arg(long, value_name = "KEY", value_delimiter = ',', value_parser = parse_key)]
  pub only: Vec<String>,
  /// Warn instead of stopping when an --only key is not stored.
  #[arg(long, requires = "only")]
  pub allow_missing: bool,
}

pub(crate) const HELP: &str = "\
Examples:
  dopbase export payment-service/production --output .env.production
  dopbase export payment-service/production --output secrets.toml
  dopbase export payment-service/production --output secrets.json
  dopbase export payment-service/production --stdout --format yaml
  dopbase export payment-service/production --stdout --format docker
  dopbase export payment-service/production --stdout --raw
  dopbase export payment-service/production --stdout --only API_KEY,DATABASE_URL
  secrets=$(dopbase export payment-service/production --stdout --format shell) && eval \"$secrets\"
";
