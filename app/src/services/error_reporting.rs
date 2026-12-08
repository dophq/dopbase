//! Error reporting from the server and its web UI to Dopbase's Sentry
//! projects. Only binaries from Dopbase's own release workflow know the
//! projects, so builds from source and forks never report.
//! `DOPBASE_ERROR_REPORTING=false` turns it off in an official binary.

use std::str::ParseBoolError;

use sentry::ClientInitGuard;

use crate::constants::config::ENV_ERROR_REPORTING;

/// The Sentry projects a binary reports to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projects {
  pub server: &'static str,
  /// The browser sends to this one directly, so the content security policy
  /// has to allow its ingest origin.
  pub ui: &'static str,
}

/// Set at compile time by `.github/workflows/release.yml`, and only on
/// `dophq/dopbase`. Both DSNs are needed; with either one missing or empty
/// the binary has no projects and reports nothing.
pub const BUILT_IN: Option<Projects> = match (
  option_env!("DOPBASE_SENTRY_SERVER_DSN"),
  option_env!("DOPBASE_SENTRY_UI_DSN"),
) {
  (Some(server), Some(ui)) if !server.is_empty() && !ui.is_empty() => Some(Projects { server, ui }),
  _ => None,
};

/// Reporting is on when the binary has projects and
/// `DOPBASE_ERROR_REPORTING` is unset or `true`. A value that is not a
/// bool is an error even in a binary without projects, so a typo shows up
/// before the setting matters.
pub fn choose(
  built_in: Option<Projects>,
  setting: Option<&str>,
) -> Result<Option<Projects>, ParseBoolError> {
  let enabled = setting.map_or(Ok(true), str::parse::<bool>)?;
  Ok(built_in.filter(|_| enabled))
}

/// Shared by the server and the UI, so an issue's release matches across
/// both projects.
pub const RELEASE: &str = concat!("dopbase@", env!("CARGO_PKG_VERSION"));

pub const ENVIRONMENT: &str = if cfg!(debug_assertions) {
  "development"
} else {
  "production"
};

pub const TRACES_SAMPLE_RATE: f32 = if cfg!(debug_assertions) { 1.0 } else { 0.1 };

/// Whether an ERROR log opens a Sentry issue. tower-http also logs every
/// 5xx response as "response failed", with no detail and grouped across
/// all routes, so it would be a second issue for one failure.
pub fn opens_issue(metadata: &tracing::Metadata<'_>) -> bool {
  *metadata.level() == tracing::Level::ERROR && metadata.target() != "tower_http::trace::on_failure"
}

/// Starts the Sentry client when reporting is on and returns the guard that
/// flushes queued events when dropped.
///
/// Call it before the async runtime starts: each runtime thread copies the
/// client from the main hub the first time it touches Sentry, so a client
/// bound later never reaches threads that already logged.
///
/// An invalid `DOPBASE_ERROR_REPORTING` starts nothing here;
/// `ServerConfig::load` rejects the value before the server starts.
pub fn init_from_environment() -> Option<ClientInitGuard> {
  let setting = std::env::var(ENV_ERROR_REPORTING).ok();
  let projects = choose(BUILT_IN, setting.as_deref()).ok().flatten()?;
  // Sentry's reqwest is built without a crypto provider and panics on its
  // first client unless one is installed. The `Err` only says another
  // provider is already in place, which serves as well.
  let _ = rustls::crypto::ring::default_provider().install_default();
  Some(sentry::init(
    sentry::ClientOptions::new()
      .dsn(projects.server)
      .release(RELEASE)
      .environment(ENVIRONMENT)
      .traces_sample_rate(TRACES_SAMPLE_RATE)
      // Otherwise the SDK reports the machine's hostname from every
      // self-hosted install.
      .server_name("dopbase")
      // A secrets manager: no client IPs, cookies or auth headers.
      .send_default_pii(false),
  ))
}
