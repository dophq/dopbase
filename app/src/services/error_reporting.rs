//! Error reporting from the server and its web UI to Dopbase's Sentry
//! projects. `DOPBASE_ERROR_REPORTING=false` turns both off.

use sentry::ClientInitGuard;

use crate::constants::config::ENV_ERROR_REPORTING;

const SERVER_DSN: &str =
  "https://3ece3e23c9c4d63c58109e1b3e5c85f5@o4512546289876992.ingest.de.sentry.io/4512546352463952";

/// The web UI's project. The browser sends to it directly, so the content
/// security policy has to allow its ingest origin.
pub const UI_DSN: &str =
  "https://22a79d047de49e8de85202daa8015dbb@o4512546289876992.ingest.de.sentry.io/4512546352857168";

/// Release builds report unless an operator turns it off. Debug builds,
/// which cover `cargo run` and the test suite, report only when asked, so
/// development never lands in the production projects.
pub const DEFAULT_ENABLED: bool = !cfg!(debug_assertions);

/// Shared by the server and the UI, so an issue's release matches across
/// both projects.
pub const RELEASE: &str = concat!("dopbase@", env!("CARGO_PKG_VERSION"));

pub const ENVIRONMENT: &str = if cfg!(debug_assertions) {
  "development"
} else {
  "production"
};

pub const TRACES_SAMPLE_RATE: f32 = if cfg!(debug_assertions) { 1.0 } else { 0.1 };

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
  let enabled = std::env::var(ENV_ERROR_REPORTING)
    .ok()
    .map_or(Ok(DEFAULT_ENABLED), |value| value.parse::<bool>())
    .unwrap_or(false);
  enabled.then(|| {
    // Sentry's reqwest is built without a crypto provider and panics on its
    // first client unless one is installed. The `Err` only says another
    // provider is already in place, which serves as well.
    let _ = rustls::crypto::ring::default_provider().install_default();
    sentry::init(
      sentry::ClientOptions::new()
        .dsn(SERVER_DSN)
        .release(RELEASE)
        .environment(ENVIRONMENT)
        .traces_sample_rate(TRACES_SAMPLE_RATE)
        // Otherwise the SDK reports the machine's hostname from every
        // self-hosted install.
        .server_name("dopbase")
        // A secrets manager: no client IPs, cookies or auth headers.
        .send_default_pii(false),
    )
  })
}
