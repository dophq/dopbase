use clap::{ArgGroup, Args};

use crate::{cli::commands::parse_key, constants::help::RUN_ENVIRONMENT_ARG_HELP};

#[derive(Args, Debug)]
// One of the two is required, so a bare `dopbase run` still shows the full
// help. Both at once is refused later, with a clearer message than clap's.
#[command(
  group(
    ArgGroup::new("child")
      .required(true)
      .multiple(true)
      .args(["command", "shell_command"])
  ),
  override_usage = "dopbase run [OPTIONS] [ENVIRONMENT_REF] -- <COMMAND>...\n       \
                    dopbase run [OPTIONS] [ENVIRONMENT_REF] --command <COMMAND>"
)]
pub struct RunArgs {
  #[arg(value_name = "ENVIRONMENT_REF", help = RUN_ENVIRONMENT_ARG_HELP)]
  pub environment: Option<String>,
  /// Inject only these secrets. Repeat the flag or separate keys with commas.
  #[arg(long, value_name = "KEY", value_delimiter = ',', value_parser = parse_key)]
  pub only: Vec<String>,
  /// Warn instead of stopping when an --only key is not stored.
  #[arg(long, requires = "only")]
  pub allow_missing: bool,
  /// Keep the existing value of these variables instead of the stored secret.
  /// Repeat the flag or separate keys with commas.
  #[arg(long, value_name = "KEY", value_delimiter = ',', value_parser = parse_key)]
  pub preserve_env: Vec<String>,
  /// Write these secrets to private temporary files for the command. Each
  /// variable then holds its file's path, and {KEY} in the arguments after
  /// -- becomes that path. Repeat the flag or separate keys with commas.
  #[arg(long, value_name = "KEY", value_delimiter = ',', value_parser = parse_key)]
  pub mount: Vec<String>,
  /// Run this command in a shell with the secrets, instead of a command
  /// after --. Use single quotes so $NAME reaches that shell.
  #[arg(short = 'c', long = "command", value_name = "COMMAND")]
  pub shell_command: Option<String>,
  /// Command to run with the injected secrets.
  #[arg(last = true)]
  pub command: Vec<String>,
}

pub(crate) const HELP: &str = "\
Examples:
  dopbase run -- npm run dev
  dopbase run env_482731 -- npm run dev
  dopbase run payment-service/development -- npm run dev
  dopbase run payment-service/production -- npm start
  dopbase run payment-service/production --only API_KEY,DATABASE_URL -- npm start
  dopbase run payment-service/development --preserve-env PORT,LOG_LEVEL -- npm run dev
  dopbase run ops/production --mount SSH_PRIVATE -- ssh -i {SSH_PRIVATE} root@203.0.113.10
  dopbase run payment-service/production --mount TLS_CERT,TLS_KEY -- curl --cert {TLS_CERT} --key {TLS_KEY} https://api.internal
  dopbase run --command 'curl -H \"Authorization: Bearer $API_TOKEN\" https://api.internal/health'
  dopbase run payment-service/production -c 'npm run migrate && npm start'
  DOPBASE_TOKEN=dbs_... dopbase run -- npm start

Use single quotes with --command so your shell leaves $NAME for the
command's shell, which has the secrets.
";
