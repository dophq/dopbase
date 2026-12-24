pub mod args;
#[doc(hidden)]
pub mod client;
#[doc(hidden)]
pub mod commands;
mod docker_env;
pub mod dotenv;
#[doc(hidden)]
pub mod environment_target;
#[doc(hidden)]
pub mod failure;
#[doc(hidden)]
pub mod local_config;
#[doc(hidden)]
pub use commands::run::cache as runtime_cache;
#[doc(hidden)]
pub mod output;
#[doc(hidden)]
pub mod project_config;
#[doc(hidden)]
pub mod prompt;
#[doc(hidden)]
pub mod secret_editor;
#[doc(hidden)]
pub mod secret_file;
pub mod secret_format;
#[doc(hidden)]
pub mod session;
mod shell_env;
#[doc(hidden)]
pub mod trust;
#[doc(hidden)]
pub mod version_check;
pub use commands::update;

pub use args::Cli;
pub use client::CliCancelled;

pub async fn execute(cli: Cli) -> anyhow::Result<i32> {
  commands::execute(cli).await
}
