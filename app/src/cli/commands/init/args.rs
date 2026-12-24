use crate::cli::{
  environment_target, environment_target::EnvironmentTarget, secret_format::SecretFormat,
};
use clap::Args;
use std::path::PathBuf;

pub(crate) const HELP: &str = "\
Examples:
  dopbase init
  dopbase init payment-service/development
  dopbase init payment-service/development --from .env
  dopbase init payment-service/development --from secrets.toml
  dopbase init payment-service/development --from secrets.json
  cat secrets.yml | dopbase init payment-service/development --from - --format yaml

init writes dopbase.json, so commands in this folder use the environment you
name. In a terminal it asks before it creates a project or environment that
doesn't exist, and offers to import ./.env into a new project. Without a
terminal it only links an existing environment, unless you pass --from.
";

#[derive(Args, Debug)]
pub struct InitArgs {
  /// Environment to link this folder to. With --from, the new project and its first environment.
  #[arg(
    value_name = "PROJECT_NAME/ENVIRONMENT_NAME",
    value_parser = environment_target::parse_init
  )]
  pub target: Option<EnvironmentTarget>,
  /// Create the project from this secret file, or - to read from stdin. Fails if the project exists.
  #[arg(long, value_name = "FILE", requires = "target")]
  pub from: Option<PathBuf>,
  /// Input format. Required for stdin; otherwise inferred from the filename.
  #[arg(long, value_enum, requires = "from")]
  pub format: Option<SecretFormat>,
}
