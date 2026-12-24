mod instance;
pub(crate) mod provision;

pub(crate) use instance::require_uninitialized;
pub use instance::{InitializationRequired, require_initialized};

use std::{
  borrow::Cow,
  collections::HashMap,
  fs::{File, OpenOptions},
  io::Write,
  sync::{Arc, LazyLock, OnceLock},
  time::Duration,
};

use anstyle::{AnsiColor, Color, Effects, Style};
use anyhow::{Context, Result};
use axum::{
  Router,
  body::Bytes,
  extract::DefaultBodyLimit,
  http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode, header},
  middleware,
  middleware::Next,
  response::{IntoResponse, Response},
};
use sentry::integrations::tower::NewSentryLayer;
use tower_http::{
  request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
  trace::TraceLayer,
};
use utoipa::openapi::security::{ApiKey, ApiKeyValue, Http, HttpAuthScheme, SecurityScheme};
use utoipa_swagger_ui::SwaggerUi;

use crate::{
  config::{ServerConfig, database_path, ensure_data_dir},
  constants::{
    api,
    config::{AUDIT_RETENTION_INTERVAL, LEGACY_PID_FILENAME},
    errors::{INTERNAL_ERROR, REQUEST_INVALID},
    limits,
  },
  http::HttpError,
  middlewares, modules,
  services::{cache::RateLimiter, crypto::CryptoService, db::DbClient, token},
  state::{AppState, SetupState},
};

/// Build runtime state for an initialized instance.
pub async fn build_state(config: ServerConfig) -> Result<AppState> {
  require_initialized(&config).await?;
  build_instance_state(config, false).await
}

/// Build state for an explicitly requested web setup or an isolated setup fixture.
pub async fn build_setup_state(config: ServerConfig) -> Result<AppState> {
  build_instance_state(config, true).await
}

pub(crate) async fn prepare_instance(config: &ServerConfig) -> Result<(DbClient, CryptoService)> {
  ensure_data_dir(&config.data_dir)?;
  let db = DbClient::connect(&config.database_url)
    .await
    .context("failed to open SQLite")?;
  db.migrate()
    .await
    .context("failed to run database migrations")?;
  if let Some(retention) = config.audit_retention() {
    crate::services::audit_chain::apply_retention(db.pool(), &retention)
      .await
      .context("failed to apply audit retention")?;
  }
  let crypto = CryptoService::initialize(db.pool(), &config.master_key.path)
    .await
    .context("failed to initialize master key")?;
  let reset_marker = config.data_dir.join(".factory-reset.pending");
  if reset_marker.exists() {
    // A reset marker is durable intent. Re-run the database phase during setup
    // so a process crash cannot leave a partially reset instance usable.
    let mut tx = db.pool().begin_with("BEGIN IMMEDIATE").await?;
    crate::services::instance_tables::wipe(&mut tx)
      .await
      .context("failed to resume factory reset")?;
    tx.commit()
      .await
      .context("failed to commit resumed factory reset")?;
    let backup_dir = config.data_dir.join("backups");
    if let Ok(entries) = std::fs::read_dir(&backup_dir) {
      for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "dop") {
          std::fs::remove_file(&path)
            .with_context(|| format!("failed to remove reset backup {}", path.display()))?;
        }
      }
    }
    std::fs::remove_file(&reset_marker)
      .with_context(|| format!("failed to clear reset marker {}", reset_marker.display()))?;
  }
  Ok((db, crypto))
}

async fn build_instance_state(
  config: ServerConfig,
  setup_enabled: bool,
) -> Result<AppState> {
  let (db, crypto) = prepare_instance(&config).await?;
  let admin_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
    .fetch_one(db.pool())
    .await?;
  // The presets are compiled in; a broken file fails here, not at the first
  // sign-in.
  modules::sso::presets::all();
  let setup_token = if setup_enabled && admin_count == 0 {
    Some(token::generate("setup_")?)
  } else {
    None
  };
  Ok(AppState {
    config: Arc::new(config),
    db,
    crypto,
    setup: Arc::new(tokio::sync::RwLock::new(SetupState { token: setup_token })),
    rate_limiter: RateLimiter::default(),
    oidc: Default::default(),
    maintenance: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    started_at: std::time::Instant::now(),
    status: Default::default(),
  })
}

pub fn router(state: AppState) -> Router {
  let request_id = HeaderName::from_static("x-request-id");
  let mut router = Router::new().merge(modules::routes(&state));
  if state.config.docs_enabled {
    let mut openapi = modules::openapi();
    openapi.info.title = "Dopbase API".to_string();
    openapi.info.description = Some(
      "API for managing Dopbase projects, environments, secrets, access, backups, and instance settings."
        .to_string(),
    );
    let components = openapi.components.get_or_insert_with(Default::default);
    components.add_security_scheme(
      "bearerAuth",
      SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
    );
    components.add_security_scheme(
      "cookieAuth",
      SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("dopbase_session"))),
    );
    components.add_security_scheme(
      "csrfHeader",
      SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new("X-Dopbase-CSRF"))),
    );
    router = router.merge(SwaggerUi::new(api::docs::UI).url(api::docs::OPENAPI, openapi));
  }
  let router = router
    .fallback(static_fallback)
    .layer(DefaultBodyLimit::max(3 * 1024 * 1024))
    .layer(middleware::from_fn(request_timeout))
    .layer(middleware::from_fn(middlewares::cli_version::check))
    .layer(TraceLayer::new_for_http());
  // `main` starts Sentry from the same setting. Without it both layers
  // would do their work on every request for nothing.
  let router = if state.config.error_reporting.is_some() {
    router
      .layer(middleware::from_fn(
        middlewares::error_reporting::transaction,
      ))
      .layer(NewSentryLayer::<axum::extract::Request>::new_from_top())
  } else {
    router
  };
  router
    .layer(PropagateRequestIdLayer::new(request_id.clone()))
    .layer(SetRequestIdLayer::new(request_id, MakeRequestUuid))
    .layer(middleware::map_response(normalize_error_response))
    .layer(middleware::from_fn_with_state(
      state.clone(),
      check_database_on_error,
    ))
    .layer(middleware::from_fn_with_state(
      state.clone(),
      maintenance_gate,
    ))
    .layer(middleware::from_fn_with_state(
      middlewares::security::content_security_policy(
        state.config.error_reporting.map(|projects| projects.ui),
      ),
      middlewares::security::headers,
    ))
    .layer(middleware::from_fn(
      middlewares::cli_version::version_header,
    ))
    .layer(middleware::from_fn_with_state(
      state.clone(),
      middlewares::client_ip::capture,
    ))
    .with_state(state)
}

/// Most requests get 30 seconds. Uploading and restoring a backup copy the
/// whole instance, and restoring a 0.1.x backup upgrades it first, so those
/// get longer. The heavy parts run off the async workers either way.
async fn request_timeout(
  request: Request<axum::body::Body>,
  next: Next,
) -> Response {
  let path = request.uri().path();
  let long = path == api::backups::UPLOAD
    || path == api::bootstrap::RESTORE
    || (path.starts_with(api::backups::COLLECTION) && path.ends_with("/restore"));
  let limit = if long {
    limits::TRANSFER_TIMEOUT
  } else {
    limits::REQUEST_TIMEOUT
  };
  match tokio::time::timeout(limit, next.run(request)).await {
    Ok(response) => response,
    Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
  }
}

async fn maintenance_gate(
  axum::extract::State(state): axum::extract::State<AppState>,
  request: Request<axum::body::Body>,
  next: Next,
) -> Response {
  if state.maintenance.load(std::sync::atomic::Ordering::SeqCst)
    && request.uri().path().starts_with(api::PREFIX)
    && !request
      .uri()
      .path()
      .starts_with(api::instance::FACTORY_RESET)
  {
    return HttpError::new(
      StatusCode::SERVICE_UNAVAILABLE,
      "INSTANCE_RESETTING",
      "The instance is being reset. Please try again shortly.",
    )
    .into_response();
  }
  next.run(request).await
}

/// A database file that is gone fails a new connection before the pool's
/// hook ever runs, as it does after the pool closed its idle connections.
/// The request then ends in a 500, so that is when to look for the file.
async fn check_database_on_error(
  axum::extract::State(state): axum::extract::State<AppState>,
  request: Request<axum::body::Body>,
  next: Next,
) -> Response {
  let response = next.run(request).await;
  if response.status().is_server_error() {
    state.db.check_file();
  }
  response
}

async fn normalize_error_response(response: Response) -> Response {
  let status = response.status();
  if !status.is_client_error() && !status.is_server_error() {
    return response;
  }
  let is_json = response
    .headers()
    .get(axum::http::header::CONTENT_TYPE)
    .and_then(|value| value.to_str().ok())
    .is_some_and(|value| value.starts_with("application/json"));
  if is_json {
    return response;
  }
  let request_id = response.headers().get("x-request-id").cloned();
  let error = if status.is_server_error() {
    HttpError::new(status, INTERNAL_ERROR, "An internal error occurred.")
  } else {
    HttpError::new(
      status,
      REQUEST_INVALID,
      "The request could not be processed.",
    )
  };
  let mut normalized = error.into_response();
  if let Some(request_id) = request_id {
    normalized.headers_mut().insert("x-request-id", request_id);
  }
  normalized
}

pub async fn serve(config: ServerConfig) -> Result<()> {
  serve_instance(config, false, None).await
}

/// The process id of a server that Dopbase 0.2.1 or earlier started in the
/// background and that still runs from `data_dir`. That server holds a lock
/// on the PID file it wrote for as long as it lives, so an unlocked file is
/// a leftover and reads as `None`. This build never signals the process; it
/// only names it, so the person can stop it.
pub fn legacy_background_pid(data_dir: &std::path::Path) -> Option<u32> {
  #[derive(serde::Deserialize)]
  struct LegacyPidFile {
    pid: u32,
  }
  let path = data_dir.join(LEGACY_PID_FILENAME);
  let file = File::open(&path).ok()?;
  match file.try_lock() {
    Err(std::fs::TryLockError::WouldBlock) => {}
    // Free, or unreadable: nothing here is known to be running.
    Ok(()) | Err(std::fs::TryLockError::Error(_)) => return None,
  }
  let contents = std::fs::read_to_string(&path).ok()?;
  serde_json::from_str::<LegacyPidFile>(&contents)
    .ok()
    .map(|file| file.pid)
}

/// How to stop the server [`legacy_background_pid`] found.
pub fn legacy_background_hint(pid: u32) -> String {
  format!(
    "An older Dopbase started a server in the background and it is still running (pid {pid}). Stop it with `kill {pid}`"
  )
}

pub fn startup_banner(
  public_url: &str,
  bind_address: &str,
  data_dir: &std::path::Path,
  docs_enabled: bool,
  web_ui_enabled: bool,
) -> String {
  let public_url = public_url.trim_end_matches('/');
  let heading = Style::new().effects(Effects::BOLD);
  let mut rows = vec![
    format!("{heading}Dopbase {}{heading:#}", env!("CARGO_PKG_VERSION")),
    "Keep control of what they can access.".to_string(),
    String::new(),
    format!("Public URL: {public_url}"),
    format!("Bind:       {bind_address}"),
    format!(
      "Admin UI:   {}",
      if web_ui_enabled {
        public_url
      } else {
        "disabled"
      }
    ),
    format!("API:        {public_url}/api/v1"),
    format!("Config:     {}", data_dir.display()),
  ];
  if docs_enabled {
    rows.push(format!("API Specs:  {public_url}/api/docs"));
  }
  rows.join("\n")
}

pub fn startup_warning(warning: &str) -> String {
  let style = Style::new()
    .fg_color(Some(Color::Ansi(AnsiColor::Yellow)))
    .effects(Effects::BOLD);
  format!("{style}Warning: {style:#}{warning}")
}

/// Formats the one-time setup token message shown on first run, including a
/// one-click link that pre-fills the token input in the Admin UI. The token is
/// appended to the URL fragment-free query so the browser can auto-fill it.
fn setup_token_message_with_email(
  public_url: &str,
  token: &str,
  email: Option<&str>,
) -> String {
  let base = public_url.trim_end_matches('/');
  let mut query = url::form_urlencoded::Serializer::new(String::new());
  query.append_pair("token", token);
  if let Some(email) = email {
    query.append_pair("email", email);
  }
  let query = query.finish();
  format!(
    "\nDopbase setup token (shown once):\n{token}\n\nOr open this link to fill it in automatically:\n{base}/setup?{query}\n"
  )
}

/// Run the existing foreground server with first-run web setup enabled.
pub(crate) async fn serve_setup(
  mut config: ServerConfig,
  email: Option<&str>,
) -> Result<()> {
  config.web_ui_enabled = true;
  serve_instance(config, true, email).await
}

async fn serve_instance(
  config: ServerConfig,
  setup_enabled: bool,
  setup_email: Option<&str>,
) -> Result<()> {
  use provision::{GeneratedSetup, StartupMode, cli_error, commit_root};
  use zeroize::Zeroizing;

  let mode = if setup_enabled {
    require_uninitialized(&config).await?;
    StartupMode::Web
  } else {
    provision::startup_mode(&config).await?
  };
  // Prepare credentials before creating files. Recheck state while holding the lock.
  let mut prepared = if let StartupMode::Generated(email) = &mode {
    let password = Zeroizing::new(token::generate("")?);
    let credentials = modules::bootstrap::service::prepare_root(email, password.to_string())
      .await
      .map_err(cli_error)?;
    Some((password, credentials))
  } else {
    None
  };
  ensure_data_dir(&config.data_dir)?;
  let _lock = InstanceLock::acquire(&config.database_url).map_err(|error| {
    match legacy_background_pid(&config.data_dir) {
      Some(pid) => anyhow::anyhow!(
        "Dopbase server is already running for this database. {}, then start the server again",
        legacy_background_hint(pid)
      ),
      None => error,
    }
  })?;
  let mode = if setup_enabled {
    require_uninitialized(&config).await?;
    StartupMode::Web
  } else {
    provision::startup_mode(&config).await?
  };
  // Listen before the port opens. Until a listener exists, a stop signal
  // gets the default action and kills the process without a clean shutdown,
  // and anyone who sees the port open may already send one.
  let stop = listen_for_stop();
  // Bind before automatic account creation so a busy port cannot consume credentials.
  let address = config.bind_addr()?;
  let listener = if matches!(mode, StartupMode::Generated(_)) {
    Some(
      tokio::net::TcpListener::bind(address)
        .await
        .with_context(|| format!("failed to bind {address}"))?,
    )
  } else {
    None
  };
  let state = match mode {
    StartupMode::Runtime => build_state(config).await?,
    StartupMode::Web => build_setup_state(config).await?,
    StartupMode::Generated(_) => build_instance_state(config, false).await?,
  };
  let listener = match listener {
    Some(listener) => listener,
    None => tokio::net::TcpListener::bind(address)
      .await
      .with_context(|| format!("failed to bind {address}"))?,
  };
  state.config.ensure_reference_files()?;
  let generated_setup = if let StartupMode::Generated(email) = mode {
    let (password, credentials) = prepared
      .take()
      .context("missing prepared root credentials")?;
    let admin_id = commit_root(&state.db, &credentials).await?;
    let setup = GeneratedSetup {
      initialized: true,
      admin_id,
      email,
      data_dir: state.config.data_dir.clone(),
      password,
    };
    state.setup.write().await.token = None;
    if let Err(error) = state.db.checkpoint().await {
      state.db.close().await;
      return Err(setup.committed_error(
        anyhow::Error::from(error).context("failed to checkpoint initialized storage"),
      ));
    }
    Some(setup)
  } else {
    None
  };
  drop(prepared);
  let setup_token = state.setup.read().await.token.clone();
  let grace = state.config.shutdown_grace_seconds;
  if let Some(setup) = &generated_setup
    && let Err(error) = crate::cli::output::print_raw(&setup.human_output())
  {
    state.db.close().await;
    return Err(setup.committed_error(error.context("failed to deliver setup output")));
  }
  drop(generated_setup);
  let public_url = state.config.public_url.trim_end_matches('/');
  anstream::eprintln!(
    "\n{}\n",
    startup_banner(
      public_url,
      &state.config.bind_address,
      &state.config.data_dir,
      state.config.docs_enabled,
      state.config.web_ui_enabled,
    )
  );
  if let Some(warning) = state.config.public_url_warning() {
    anstream::eprintln!("{}\n", startup_warning(&warning));
  }
  if let Some(warning) = state.config.features_warning() {
    anstream::eprintln!("{}\n", startup_warning(&warning));
  }
  if let Some(setup) = setup_token.as_deref() {
    eprintln!(
      "{}",
      setup_token_message_with_email(public_url, setup, setup_email)
    );
  }
  tracing::info!(%address,"Dopbase server started");
  // The audit head goes to the log at startup and shutdown, so the log
  // collector keeps a copy of it outside the database.
  crate::services::audit_chain::log_checkpoint(state.db.pool()).await;
  // Startup already applied retention in prepare_instance; this keeps it
  // applied while the server runs.
  let retention_task = state.config.audit_retention().map(|retention| {
    crate::services::audit_chain::spawn_retention(
      state.db.pool().clone(),
      retention,
      AUDIT_RETENTION_INTERVAL,
    )
  });
  // Tells the timer below when the stop signal arrived.
  let (draining, drain_started) = tokio::sync::oneshot::channel::<()>();
  let database_gone = state.db.gone();
  // Connection info carries the peer address the audit log records.
  let serve = axum::serve(
    listener,
    router(state.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>(),
  )
  .with_graceful_shutdown(async move {
    tokio::select! {
      () = stop => {}
      () = database_gone => {}
    }
    // The receiver is gone only when serving has already ended, and then
    // nobody is left to tell.
    let _ = draining.send(());
  })
  .into_future();
  let grace_over = async {
    match drain_started.await {
      Ok(()) => tokio::time::sleep(Duration::from_secs(grace)).await,
      // Serving ended without a signal, so there is nothing to time.
      Err(_) => std::future::pending::<()>().await,
    }
  };
  // `shutdown_grace_seconds` bounds the wait for open requests. Past it the
  // server stops accepting and goes on to close; a request still open ends
  // with the process.
  let (serve_result, drained) = tokio::select! {
    result = serve => (result, true),
    () = grace_over => {
      tracing::warn!(grace, "requests were still open after the shutdown grace period");
      (Ok(()), false)
    }
  };
  if let Some(task) = retention_task {
    task.abort();
  }
  serve_result?;
  let database_gone = state.db.is_gone();
  // With the file gone, the audit head and the checkpoint would only reach
  // the deleted file, or a file someone else created at its path.
  if !database_gone {
    crate::services::audit_chain::log_checkpoint(state.db.pool()).await;
    if let Err(error) = state.db.checkpoint().await {
      tracing::warn!(%error, "failed to checkpoint SQLite WAL during shutdown");
    }
  }
  // Requests cut off above may still hold connections, so the close gets a
  // short wait in that case.
  let close_wait = if drained {
    Duration::from_secs(grace)
  } else {
    CLOSE_AFTER_FORCED_DRAIN
  };
  if tokio::time::timeout(close_wait, state.db.close())
    .await
    .is_err()
  {
    tracing::warn!("the database was still in use when the server exited");
  }
  if database_gone {
    anyhow::bail!(
      "the database {} was deleted or replaced while the server was running, so the server stopped",
      database_path(&state.config.database_url)?.display()
    );
  }
  Ok(())
}

/// How long closing the database may take once the grace period has
/// already run out on open requests.
const CLOSE_AFTER_FORCED_DRAIN: Duration = Duration::from_secs(2);

/// Starts listening for Ctrl+C and SIGTERM, and returns a future that ends
/// on the first of them. The listeners exist from this call on, so a signal
/// that arrives before the future is first polled still ends it.
#[cfg(unix)]
fn listen_for_stop() -> impl Future<Output = ()> + Send + 'static {
  use tokio::signal::unix::{SignalKind, signal};

  let interrupt = signal(SignalKind::interrupt())
    .inspect_err(|error| {
      tracing::error!(%error, "could not listen for Ctrl+C; stop the server with SIGTERM");
    })
    .ok();
  let terminate = signal(SignalKind::terminate())
    .inspect_err(|error| {
      tracing::error!(%error, "could not listen for SIGTERM; stop the server with Ctrl+C");
    })
    .ok();
  async move {
    tokio::select! {
      () = received(interrupt) => {}
      () = received(terminate) => {}
    }
  }
}

/// Ends when `listener` sees its signal. Without a listener that signal
/// can't stop the server, which is not a reason to stop it now.
#[cfg(unix)]
async fn received(listener: Option<tokio::signal::unix::Signal>) {
  match listener {
    Some(mut listener) => {
      listener.recv().await;
    }
    None => std::future::pending().await,
  }
}

/// Starts listening for Ctrl+C and Ctrl+Break, and returns a future that
/// ends on the first of them. Ctrl+Break is what a process manager sends
/// a console program on Windows.
#[cfg(not(unix))]
fn listen_for_stop() -> impl Future<Output = ()> + Send + 'static {
  use tokio::signal::windows::{ctrl_break, ctrl_c};

  let interrupt = ctrl_c()
    .inspect_err(|error| {
      tracing::error!(%error, "could not listen for Ctrl+C; stop the server with Ctrl+Break");
    })
    .ok();
  let interrupt_break = ctrl_break()
    .inspect_err(|error| {
      tracing::error!(%error, "could not listen for Ctrl+Break; stop the server with Ctrl+C");
    })
    .ok();
  async move {
    // No listener means no such key. It does not mean "stop now".
    let interrupt = async {
      match interrupt {
        Some(mut listener) => listener.recv().await,
        None => std::future::pending().await,
      }
    };
    let interrupt_break = async {
      match interrupt_break {
        Some(mut listener) => listener.recv().await,
        None => std::future::pending().await,
      }
    };
    tokio::select! {
      _ = interrupt => {}
      _ = interrupt_break => {}
    }
  }
}

pub struct InstanceLock {
  file: File,
}
impl InstanceLock {
  pub fn acquire(database_url: &str) -> Result<Option<Self>> {
    if database_url.contains(":memory:") {
      return Ok(None);
    }
    let file = Self::open(database_url)?;
    file
      .try_lock()
      .context(
        "Dopbase server is already running for this database. \nStop the running server before starting another one",
      )?;
    Ok(Some(Self { file }))
  }

  /// Take the lock if no server holds it. `None` means a server is running
  /// for this database (or the database is in memory).
  pub fn acquire_if_free(database_url: &str) -> Result<Option<Self>> {
    if database_url.contains(":memory:") {
      return Ok(None);
    }
    let file = Self::open(database_url)?;
    match file.try_lock() {
      Ok(()) => Ok(Some(Self { file })),
      Err(std::fs::TryLockError::WouldBlock) => Ok(None),
      Err(std::fs::TryLockError::Error(error)) => {
        Err(error).context("failed to take the Dopbase database lock")
      }
    }
  }

  pub fn is_held(database_url: &str) -> Result<bool> {
    if database_url.contains(":memory:") {
      return Ok(false);
    }
    let path = Self::lock_path(database_url)?;
    if !path.exists() {
      return Ok(false);
    }
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    match file.try_lock() {
      Ok(()) => {
        file.unlock()?;
        Ok(false)
      }
      Err(std::fs::TryLockError::WouldBlock) => Ok(true),
      Err(std::fs::TryLockError::Error(error)) => {
        Err(error).context("failed to inspect the Dopbase database lock")
      }
    }
  }

  fn open(database_url: &str) -> Result<File> {
    let lock = Self::lock_path(database_url)?;
    if let Some(parent) = lock.parent() {
      std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
      .create(true)
      .truncate(false)
      .read(true)
      .write(true)
      .open(&lock)?;
    Ok(file)
  }

  fn lock_path(database_url: &str) -> Result<std::path::PathBuf> {
    let database = database_path(database_url)?;
    Ok(std::path::PathBuf::from(format!(
      "{}.lock",
      database.display()
    )))
  }
}
impl Drop for InstanceLock {
  fn drop(&mut self) {
    let _ = self.file.unlock();
  }
}

/// The files of the UI. Only these are compressed, never an answer of the
/// API: with a secret in the body, the compressed size can give the secret
/// away.
async fn static_fallback(
  axum::extract::State(state): axum::extract::State<AppState>,
  request: axum::extract::Request,
) -> Response {
  let path = request.uri().path();
  if path.starts_with(api::PREFIX) {
    return HttpError::not_found(REQUEST_INVALID, "The requested API route was not found.")
      .into_response();
  }
  if !state.config.web_ui_enabled {
    return HttpError::not_found(REQUEST_INVALID, "The requested route was not found.")
      .into_response();
  }
  let gzip = accepts_gzip(request.headers());
  embedded_asset(path, gzip).unwrap_or_else(|| {
    // Asset-looking paths must 404 instead of falling back to
    // index.html — serving HTML for a missing .js/.css masks broken
    // asset URLs as a silently blank page ("Failed to load module
    // script" with an HTML MIME type).
    if looks_like_asset(path) {
      return StatusCode::NOT_FOUND.into_response();
    }
    embedded_asset("/index.html", gzip).unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
  })
}

/// Whether the client takes gzip. A `q` of 0 refuses a coding, and `*`
/// speaks for every coding the header doesn't name.
fn accepts_gzip(headers: &HeaderMap) -> bool {
  let codings = headers
    .get_all(header::ACCEPT_ENCODING)
    .iter()
    .filter_map(|value| value.to_str().ok())
    .flat_map(|value| value.split(','));
  let mut any = false;
  for coding in codings {
    let mut parts = coding.split(';').map(str::trim);
    let name = parts.next().unwrap_or_default();
    // A weight that can't be read counts as a refusal: every client can
    // read the plain copy.
    let accepted = parts
      .find_map(|part| part.strip_prefix("q=").or_else(|| part.strip_prefix("Q=")))
      .is_none_or(|weight| weight.parse::<f32>().is_ok_and(|weight| weight > 0.0));
    if name.eq_ignore_ascii_case("gzip") || name.eq_ignore_ascii_case("x-gzip") {
      return accepted;
    }
    if name == "*" {
      any = accepted;
    }
  }
  any
}

#[derive(rust_embed::RustEmbed)]
#[folder = "../ui/dist/"]
struct AdminAssets;

/// Whether a path names a file, so a missing one gets a 404. Nothing under
/// `/assets/` is a page of the UI, whatever its name looks like.
fn looks_like_asset(path: &str) -> bool {
  const ASSET_EXTENSIONS: [&str; 12] = [
    "js", "mjs", "css", "map", "woff", "woff2", "ttf", "otf", "svg", "png", "jpg", "ico",
  ];
  if path.starts_with("/assets/") {
    return true;
  }
  let name = path.rsplit('/').next().unwrap_or(path);
  name
    .rsplit_once('.')
    .is_some_and(|(_, ext)| ASSET_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn embedded_asset(
  path: &str,
  gzip: bool,
) -> Option<Response> {
  let key = path.trim_start_matches('/');
  let key = if key.is_empty() { "index.html" } else { key };
  let asset = AdminAssets::get(key)?;
  let compressed = if gzip { gzip_copy(key, &asset) } else { None };
  let is_compressed = compressed.is_some();
  let body = compressed.unwrap_or(match asset.data {
    // A release build embeds the files, so this is a pointer into the binary
    // and nothing is copied per request.
    Cow::Borrowed(bytes) => Bytes::from_static(bytes),
    Cow::Owned(bytes) => Bytes::from(bytes),
  });
  let mut response = body.into_response();
  let headers = response.headers_mut();
  let mime = mime_guess::from_path(key).first_or_octet_stream();
  headers.insert(
    header::CONTENT_TYPE,
    HeaderValue::from_str(mime.as_ref()).ok()?,
  );
  if is_compressed {
    headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
  }
  if is_text(key) {
    // On the plain copy too, or a cache could hand it to every client.
    headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
  }
  // Vite puts a hash of the content in the name of every file directly under
  // `assets/`, so those never change. The rest may keep their name when they
  // do.
  let hashed = key
    .strip_prefix("assets/")
    .is_some_and(|name| !name.contains('/'));
  let cache = if key == "index.html" {
    "no-cache"
  } else if hashed {
    "public, max-age=31536000, immutable"
  } else {
    "public, max-age=3600"
  };
  headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
  Some(response)
}

/// Whether gzip makes the file smaller. Fonts and photos are compressed
/// already.
fn is_text(key: &str) -> bool {
  let mime = mime_guess::from_path(key).first_or_octet_stream();
  mime.type_() == mime_guess::mime::TEXT || mime == mime_guess::mime::IMAGE_SVG
}

struct GzipCopy {
  /// The SHA-256 of the file this was made from.
  source: [u8; 32],
  body: Bytes,
}

/// A slot for each text file of the UI, filled the first time a client that
/// takes gzip asks for the file. The keys are the files, so asking for other
/// paths can't make it grow.
static GZIP_COPIES: LazyLock<HashMap<Cow<'static, str>, OnceLock<GzipCopy>>> =
  LazyLock::new(|| {
    AdminAssets::iter()
      .filter(|key| is_text(key))
      .map(|key| (key, OnceLock::new()))
      .collect()
  });

/// The file with gzip, or `None` when it isn't a text file.
fn gzip_copy(
  key: &str,
  asset: &rust_embed::EmbeddedFile,
) -> Option<Bytes> {
  let source = asset.metadata.sha256_hash();
  let copy = GZIP_COPIES.get(key)?.get_or_init(|| GzipCopy {
    source,
    body: gzip(&asset.data),
  });
  // A debug build reads the files from `ui/dist` on each request, so a new
  // UI build can change one while the server runs.
  Some(if copy.source == source {
    copy.body.clone()
  } else {
    gzip(&asset.data)
  })
}

fn gzip(data: &[u8]) -> Bytes {
  let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
  encoder
    .write_all(data)
    .and_then(|()| encoder.finish())
    .expect("writing to memory cannot fail")
    .into()
}
