use sentry::integrations::tracing::{ErrorLayer, LogLayer, SpanLayer};
use tracing_subscriber::{
  EnvFilter,
  filter::{LevelFilter, filter_fn},
  prelude::*,
};

// No `#[tokio::main]`: Sentry has to start before the runtime does.
fn main() {
  let cli = app::cli::Cli::parse_with_help();
  let error_reporting = if cli.runs_server() {
    app::services::error_reporting::init_from_environment()
  } else {
    None
  };
  let reporting = error_reporting.is_some();
  tracing_subscriber::registry()
    .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "app=info,tower_http=info".into()))
    .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
    .with(reporting.then(|| SpanLayer::new().with_filter(LevelFilter::INFO)))
    .with(reporting.then(|| LogLayer::new().with_filter(LevelFilter::INFO)))
    .with(reporting.then(|| {
      ErrorLayer::new().with_filter(filter_fn(app::services::error_reporting::opens_issue))
    }))
    .init();
  let json = cli.json;
  // The runtime stays alive until `process::exit`, as it did under
  // `#[tokio::main]`: dropping it would wait on blocking tasks such as a
  // prompt still reading stdin.
  let runtime = tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .build();
  let result = match &runtime {
    Ok(runtime) => runtime.block_on(app::cli::execute(cli)),
    Err(error) => Err(anyhow::anyhow!(
      "could not start the async runtime: {error}"
    )),
  };
  // `process::exit` skips destructors, and dropping the guard is what sends
  // the events still queued.
  drop(error_reporting);
  match result {
    Ok(code) => std::process::exit(code),
    Err(error) => {
      if let Some(cancelled) = error.downcast_ref::<app::cli::CliCancelled>() {
        if json {
          eprintln!(
            "{}",
            serde_json::json!({"success":false,"error":{"CLI_CANCELLED":cancelled.to_string()}})
          );
        } else {
          eprintln!("{cancelled}");
        }
        std::process::exit(130)
      } else if let Some(required) = error.downcast_ref::<app::server::InitializationRequired>() {
        if json {
          println!(
            "{}",
            serde_json::json!({
              "success": false,
              "info": {
                "code": "SETUP_REQUIRED",
                "message": required.to_string(),
                "data_dir": required.data_dir,
                "config_file": required.config_path,
              }
            })
          );
        } else {
          app::cli::output::print_info(&required.to_string());
        }
        std::process::exit(1)
      } else if json {
        if let Some(initialized) =
          error.downcast_ref::<app::cli::commands::server::SetupCommittedError>()
        {
          eprintln!(
            "{}",
            serde_json::json!({"success":false,"initialized":true,"email":initialized.email,"data_dir":initialized.data_dir,"error":{"CLI_ERROR":initialized.to_string()}})
          );
          std::process::exit(1);
        }
        eprintln!(
          "{}",
          serde_json::json!({"success":false,"error":{"CLI_ERROR":error.to_string()}})
        );
        std::process::exit(1)
      } else {
        let style = anstyle::Style::new()
          .fg_color(Some(anstyle::Color::Ansi(anstyle::AnsiColor::Red)))
          .effects(anstyle::Effects::BOLD);
        anstream::eprintln!("{style}Error:{style:#} {error:#}");
        std::process::exit(1)
      }
    }
  }
}
