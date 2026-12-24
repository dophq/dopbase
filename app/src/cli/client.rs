use super::{
  local_config::{ResolvedServer, normalize},
  prompt,
  session::{self, Slot},
  trust, version_check,
};
use crate::constants::{api, client::USER_AGENT, config::ENV_TOKEN, limits};
use anyhow::{Context, Result, bail};
use reqwest::Method;
use serde::{Deserialize, Serialize, de::IgnoredAny};
use serde_json::{Value, json};
use std::{
  collections::BTreeMap,
  env, fmt,
  io::{self, IsTerminal},
  path::PathBuf,
  sync::atomic::{AtomicBool, Ordering},
  time::Duration,
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug)]
pub enum CliCancelled {
  Login,
  Setup,
  TokenInput,
  PasswordConfirmation,
  ServerSwitch,
  Confirmation,
  SecretInput,
}

impl fmt::Display for CliCancelled {
  fn fmt(
    &self,
    formatter: &mut fmt::Formatter<'_>,
  ) -> fmt::Result {
    formatter.write_str(match self {
      Self::Login => "Login cancelled.",
      Self::Setup => "Setup cancelled.",
      Self::TokenInput => "Token input cancelled.",
      Self::PasswordConfirmation => "Password confirmation cancelled.",
      Self::ServerSwitch => "Server switch cancelled.",
      Self::Confirmation => "Operation cancelled.",
      Self::SecretInput => "Secret input cancelled.",
    })
  }
}

impl std::error::Error for CliCancelled {}

#[derive(Debug)]
pub(crate) struct AvailabilityError {
  message: String,
  timed_out: bool,
}

impl AvailabilityError {
  pub(crate) fn new(message: impl Into<String>) -> Self {
    Self {
      message: message.into(),
      timed_out: false,
    }
  }

  pub(crate) fn timed_out(message: impl Into<String>) -> Self {
    Self {
      message: message.into(),
      timed_out: true,
    }
  }
}

impl fmt::Display for AvailabilityError {
  fn fmt(
    &self,
    formatter: &mut fmt::Formatter<'_>,
  ) -> fmt::Result {
    formatter.write_str(&self.message)
  }
}

impl std::error::Error for AvailabilityError {}

pub(crate) fn is_availability_error(error: &anyhow::Error) -> bool {
  error.downcast_ref::<AvailabilityError>().is_some()
}

/// Whether a second try may help: the server was unavailable, but failed
/// quickly. After a timeout a retry only adds load to a slow server, since
/// every runtime fetch writes an audit record.
pub(crate) fn is_retryable(error: &anyhow::Error) -> bool {
  error
    .downcast_ref::<AvailabilityError>()
    .is_some_and(|error| !error.timed_out)
}

/// Nothing accepted the connection: no server is listening at the address.
/// Unlike a timeout or a bad response, this says nothing about what would
/// answer there once a server starts.
#[derive(Debug)]
pub(crate) struct UnreachableError {
  message: String,
}

impl fmt::Display for UnreachableError {
  fn fmt(
    &self,
    formatter: &mut fmt::Formatter<'_>,
  ) -> fmt::Result {
    formatter.write_str(&self.message)
  }
}

impl std::error::Error for UnreachableError {}

pub(crate) fn is_unreachable_error(error: &anyhow::Error) -> bool {
  error.downcast_ref::<UnreachableError>().is_some()
}

#[derive(Debug)]
struct ResponseError {
  status: reqwest::StatusCode,
  message: String,
  /// The server's messages by code. Empty when its answer named none.
  codes: BTreeMap<String, String>,
}

/// The part of the API's error envelope the CLI reads.
#[derive(Deserialize)]
struct ErrorEnvelope {
  error: BTreeMap<String, ErrorMessage>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ErrorMessage {
  Text(String),
  Other(IgnoredAny),
}

impl ResponseError {
  /// The refusal in `body`. `fallback` stands in for a message that isn't
  /// text.
  fn from_body(
    status: reqwest::StatusCode,
    body: &Value,
    fallback: &str,
  ) -> Self {
    let codes: BTreeMap<String, String> = ErrorEnvelope::deserialize(body)
      .map(|envelope| envelope.error)
      .unwrap_or_default()
      .into_iter()
      .map(|(code, message)| match message {
        ErrorMessage::Text(text) => (code, text),
        ErrorMessage::Other(_) => (code, fallback.to_owned()),
      })
      .collect();
    let message = if codes.is_empty() {
      format!("server returned {status}")
    } else {
      codes
        .iter()
        .map(|(code, message)| format!("{code}: {message}"))
        .collect::<Vec<_>>()
        .join("\n")
    };
    Self {
      status,
      message,
      codes,
    }
  }
}

impl fmt::Display for ResponseError {
  fn fmt(
    &self,
    formatter: &mut fmt::Formatter<'_>,
  ) -> fmt::Result {
    formatter.write_str(&self.message)
  }
}

impl std::error::Error for ResponseError {}

#[doc(hidden)]
pub fn is_authentication_error(error: &anyhow::Error) -> bool {
  error
    .downcast_ref::<ResponseError>()
    .is_some_and(|error| error.status == reqwest::StatusCode::UNAUTHORIZED)
}

/// The 404 a server returns for a route it doesn't have, so the CLI can
/// tell an older server from a missing resource.
pub(crate) fn is_missing_route(error: &anyhow::Error) -> bool {
  error.downcast_ref::<ResponseError>().is_some_and(|error| {
    error.status == reqwest::StatusCode::NOT_FOUND
      && error
        .codes
        .contains_key(crate::constants::errors::REQUEST_INVALID)
  })
}

/// The server's message for `code`, when `error` carries that code.
pub(crate) fn coded_message<'a>(
  error: &'a anyhow::Error,
  code: &str,
) -> Option<&'a str> {
  response_codes(error)?.get(code).map(String::as_str)
}

/// The server's messages by code, when `error` is an answer that named any.
pub(crate) fn response_codes(error: &anyhow::Error) -> Option<&BTreeMap<String, String>> {
  let codes = &error.downcast_ref::<ResponseError>()?.codes;
  (!codes.is_empty()).then_some(codes)
}

/// The HTTP status the server answered with, when `error` is its answer.
pub(crate) fn response_status(error: &anyhow::Error) -> Option<reqwest::StatusCode> {
  Some(error.downcast_ref::<ResponseError>()?.status)
}

/// The status of a server refusing the credential itself: 401 for one it
/// doesn't know or that expired, 403 for one that can't be used here, such
/// as a runner token on a person's command. Any other failure says nothing
/// about the credential.
fn refused_status(error: &anyhow::Error) -> Option<reqwest::StatusCode> {
  response_status(error).filter(|status| {
    *status == reqwest::StatusCode::UNAUTHORIZED || *status == reqwest::StatusCode::FORBIDDEN
  })
}

/// What to tell someone whose credential the server refused with `status`
/// when no prompt can sign them in. Where the credential came from decides
/// the fix.
#[doc(hidden)]
pub fn refused_credential(
  source: CredentialSource,
  status: reqwest::StatusCode,
) -> &'static str {
  let unusable = status == reqwest::StatusCode::FORBIDDEN;
  match source {
    CredentialSource::Environment if unusable => {
      "the token in DOPBASE_TOKEN can't run this command. Use a personal token, or unset DOPBASE_TOKEN to use your login"
    }
    CredentialSource::Environment => {
      "the token in DOPBASE_TOKEN is invalid, expired or revoked. Set a valid token, or unset DOPBASE_TOKEN to use your login"
    }
    CredentialSource::FolderToken if unusable => {
      "this project's saved token can't run this command. Run `dopbase login` in a terminal, or set DOPBASE_TOKEN to a personal token"
    }
    CredentialSource::FolderToken => {
      "this project's saved token is invalid, expired or revoked. Run `dopbase login` in a terminal, or set DOPBASE_TOKEN"
    }
    // The saved login can hold a runner token, which the session route
    // refuses with 403, so it gets the same split as the other sources.
    CredentialSource::EncryptedSession if unusable => {
      "your saved login can't run this command. Run `dopbase login` in a terminal, or set DOPBASE_TOKEN to a personal token"
    }
    CredentialSource::EncryptedSession | CredentialSource::None => {
      "your saved login has expired. Run `dopbase login` in a terminal, or set DOPBASE_TOKEN for automation"
    }
  }
}

#[doc(hidden)]
pub fn is_conflict_error(error: &anyhow::Error) -> bool {
  error
    .downcast_ref::<ResponseError>()
    .is_some_and(|error| error.status == reqwest::StatusCode::CONFLICT)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CredentialSource {
  Environment,
  /// A token saved for the project folder the command runs in.
  FolderToken,
  EncryptedSession,
  #[default]
  None,
}

impl CredentialSource {
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Environment => "environment",
      Self::FolderToken => "folder_token",
      Self::EncryptedSession => "encrypted_session",
      Self::None => "none",
    }
  }
}

#[derive(Default)]
pub struct Credential {
  pub token: Option<String>,
  pub source: CredentialSource,
  pub email: Option<String>,
  /// The folder a folder token was saved for.
  pub folder: Option<PathBuf>,
  /// Your login for the same server, tried once when the server refuses a
  /// folder token.
  pub fallback: Option<String>,
}

impl Credential {
  /// Names the run cache this credential reads and writes. Each saved
  /// credential gets its own, so two on one server don't reset each other.
  pub fn cache_slot(&self) -> String {
    match (self.source, &self.folder) {
      (CredentialSource::FolderToken, Some(folder)) => folder_cache_slot(folder),
      (CredentialSource::Environment, _) => ENVIRONMENT_CACHE_SLOT.into(),
      _ => LOGIN_CACHE_SLOT.into(),
    }
  }
}

const ENVIRONMENT_CACHE_SLOT: &str = "environment";
/// The run cache for your login, which is also the one listed while no
/// cache exists yet.
pub const LOGIN_CACHE_SLOT: &str = "login";

fn folder_cache_slot(folder: &std::path::Path) -> String {
  format!("folder:{}", folder.display())
}

/// Every run cache a command on `server` in this folder could use, whatever
/// credential it ends up with.
pub fn cache_slots(server: &ResolvedServer) -> Vec<String> {
  let mut slots = vec![
    ENVIRONMENT_CACHE_SLOT.to_owned(),
    LOGIN_CACHE_SLOT.to_owned(),
  ];
  if let Some(file) = &server.project_file {
    slots.push(folder_cache_slot(&file.folder));
  }
  slots
}

pub struct ApiClient {
  pub base_url: String,
  client: reqwest::Client,
  /// Wiped when the client is dropped.
  token: Option<Zeroizing<String>>,
  /// Your login, for when the server refuses `token`, a folder token.
  fallback: Option<Zeroizing<String>>,
  /// Set once a refusal switched this client to `fallback`, so later
  /// requests in the same command don't try the refused token again.
  /// Atomic because requests take `&self`.
  on_fallback: AtomicBool,
  cache_slot: String,
  request_timeout: Duration,
  /// For backups sent or fetched whole and for a restore.
  transfer_timeout: Duration,
  /// For a whole runtime fetch, its retry included.
  runtime_timeout: Duration,
}

const MAX_RUNTIME_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

impl ApiClient {
  pub fn new(
    server: &ResolvedServer,
    token: Option<String>,
  ) -> Result<Self> {
    let base_url = normalize(&server.url)?;
    Ok(Self {
      client: http_client(&base_url, limits::CONNECT_TIMEOUT)?,
      base_url,
      // Moved in, so the buffer wiped on drop is the caller's own.
      token: token.map(Zeroizing::new),
      fallback: None,
      on_fallback: AtomicBool::new(false),
      cache_slot: LOGIN_CACHE_SLOT.into(),
      request_timeout: limits::REQUEST_TIMEOUT,
      transfer_timeout: limits::TRANSFER_TIMEOUT,
      runtime_timeout: limits::RUNTIME_FETCH_TIMEOUT,
    })
  }

  /// The client for a saved or given credential, with its login fallback
  /// and its own run cache.
  pub fn for_credential(
    server: &ResolvedServer,
    credential: Credential,
  ) -> Result<Self> {
    let cache_slot = credential.cache_slot();
    let mut client = Self::new(server, credential.token)?;
    client.fallback = credential.fallback.map(Zeroizing::new);
    client.cache_slot = cache_slot;
    Ok(client)
  }

  /// Shorter limits, so tests can reach them without waiting minutes.
  #[doc(hidden)]
  pub fn with_timeouts(
    mut self,
    request: Duration,
    transfer: Duration,
  ) -> Self {
    self.request_timeout = request;
    self.transfer_timeout = transfer;
    self
  }

  /// A shorter limit for a runtime fetch, for the same reason.
  #[doc(hidden)]
  pub fn with_runtime_timeout(
    mut self,
    runtime: Duration,
  ) -> Self {
    self.runtime_timeout = runtime;
    self
  }

  pub(crate) fn runtime_timeout(&self) -> Duration {
    self.runtime_timeout
  }

  /// A shorter connect limit, for the same reason.
  #[doc(hidden)]
  pub fn with_connect_timeout(
    mut self,
    connect: Duration,
  ) -> Result<Self> {
    self.client = http_client(&self.base_url, connect)?;
    Ok(self)
  }

  pub async fn request(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
  ) -> Result<Value> {
    self
      .request_inner(method, path, body, false, self.request_timeout)
      .await
  }

  /// [`ApiClient::request`] for a call that copies a whole instance, such as
  /// a restore, under the transfer limit.
  pub(crate) async fn request_transfer(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
  ) -> Result<Value> {
    self
      .request_inner(method, path, body, false, self.transfer_timeout)
      .await
  }

  pub(crate) async fn request_json<T>(
    &self,
    method: Method,
    path: &str,
    body: &T,
  ) -> Result<Value>
  where
    T: Serialize + ?Sized,
  {
    let body = serde_json::to_value(body).context("failed to encode the request body")?;
    self
      .request_inner(method, path, Some(body), false, self.request_timeout)
      .await
  }

  pub(crate) async fn request_runtime(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
  ) -> Result<Value> {
    self
      .request_inner(method, path, body, true, self.request_timeout)
      .await
  }

  /// Sends a request once, and once more with your login when the server
  /// refuses a folder token. A refusal comes before the server changes
  /// anything, so the retry can't apply a change twice.
  async fn request_inner(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
    classify_availability: bool,
    limit: Duration,
  ) -> Result<Value> {
    // Copied only when a retry is possible.
    let retry_body = self.can_fall_back().then(|| body.clone());
    let result = self
      .send_once(method.clone(), path, body, classify_availability, limit)
      .await;
    match (result, retry_body) {
      (Err(error), Some(body)) if self.falls_back(&error, &method) => {
        self
          .send_once(method, path, body, classify_availability, limit)
          .await
      }
      (result, _) => result,
    }
  }

  fn can_fall_back(&self) -> bool {
    self.fallback.is_some() && !self.on_fallback.load(Ordering::Relaxed)
  }

  /// Whether `error` refuses the folder token in a way your login may not
  /// be refused. A 401 (revoked or expired) switches for every request. A
  /// 403 switches only for a change: a read the token can't make is not one
  /// to make with another identity behind your back.
  fn falls_back(
    &self,
    error: &anyhow::Error,
    method: &Method,
  ) -> bool {
    let Some(status) = response_status(error) else {
      return false;
    };
    let write = !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    if status == reqwest::StatusCode::UNAUTHORIZED {
      eprintln!(
        "Dopbase warning: this project's token was refused, so your login is used instead. Run `dopbase login` to replace it."
      );
    } else if status == reqwest::StatusCode::FORBIDDEN && write {
      eprintln!("Dopbase: this project's token can't do that, so your login is used instead.");
    } else {
      return false;
    }
    self.on_fallback.store(true, Ordering::Relaxed);
    true
  }

  async fn send_once(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
    classify_availability: bool,
    limit: Duration,
  ) -> Result<Value> {
    let empty_post = method == Method::POST && body.is_none();
    let mut request = self.request_builder(method, path)?;
    if let Some(body) = body {
      request = request.json(&body);
    } else if empty_post {
      request = request.header(reqwest::header::CONTENT_LENGTH, 0);
    }
    self
      .send_request(request, classify_availability, limit)
      .await
  }

  fn request_builder(
    &self,
    method: Method,
    path: &str,
  ) -> Result<reqwest::RequestBuilder> {
    let request = self.client.request(method, self.url(path)?);
    Ok(if let Some(token) = self.active_token() {
      request.bearer_auth(token.as_str())
    } else {
      request
    })
  }

  /// The address for `path` on this server. Path values are encoded when the
  /// path is built, but a URL parser still reads a segment of `.` or `..`
  /// (encoded or not) as a step up, so a path that comes out different from
  /// the one built is refused before anything is sent.
  fn url(
    &self,
    path: &str,
  ) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(&format!("{}{}", self.base_url, path))
      .with_context(|| format!("could not build a request address for {path}"))?;
    let base_path = reqwest::Url::parse(&self.base_url)
      .context("the server address is not a valid URL")?
      .path()
      .trim_end_matches('/')
      .to_owned();
    let built = path.split_once('?').map_or(path, |(path, _)| path);
    if url.fragment().is_some() || url.path() != format!("{base_path}{built}") {
      bail!("refusing to send a request for {path}: a name or id in it would change where it goes");
    }
    Ok(url)
  }

  /// Send one request, which must finish within `limit`, body included.
  /// Every response goes through here so the CLI always sees the server's
  /// version header.
  async fn send(
    &self,
    request: reqwest::RequestBuilder,
    classify_availability: bool,
    limit: Duration,
  ) -> Result<reqwest::Response> {
    let response = request
      .timeout(limit)
      .send()
      .await
      .map_err(|error| transport_error(&error, &self.base_url, classify_availability, limit))?;
    version_check::note(response.headers());
    Ok(response)
  }

  async fn send_request(
    &self,
    request: reqwest::RequestBuilder,
    classify_availability: bool,
    limit: Duration,
  ) -> Result<Value> {
    let response = self.send(request, classify_availability, limit).await?;
    let status = response.status();
    if classify_availability && status.is_server_error() {
      return Err(
        AvailabilityError::new(format!("Dopbase at {} returned {status}", self.base_url)).into(),
      );
    }
    let bytes = if classify_availability {
      read_limited_response(response, MAX_RUNTIME_RESPONSE_BYTES, &self.base_url).await?
    } else {
      // Takes the buffer over when this is its only owner, so the wipe
      // below reaches the body itself. A shared buffer is still copied.
      Vec::from(
        response
          .bytes()
          .await
          .context("failed to read server response body")?,
      )
    };
    let bytes = Zeroizing::new(bytes);
    let mut value: Value = match serde_json::from_slice(&bytes) {
      Ok(value) => value,
      Err(_) if !status.is_success() => {
        return Err(
          ResponseError {
            status,
            message: format!("server returned {status} (non-JSON response)"),
            codes: BTreeMap::new(),
          }
          .into(),
        );
      }
      Err(error) => return Err(error).context("server returned an invalid JSON response"),
    };
    if !status.is_success() {
      return Err(ResponseError::from_body(status, &value, "Request failed.").into());
    }
    Ok(
      value
        .get_mut("data")
        .map(Value::take)
        .unwrap_or(Value::Null),
    )
  }

  pub async fn health(&self) -> Result<Value> {
    self.request(Method::GET, api::health::ROOT, None).await
  }

  pub async fn download_bytes(
    &self,
    path: &str,
  ) -> Result<Vec<u8>> {
    let request = self.request_builder(Method::GET, path)?;
    let response = self.send(request, false, self.transfer_timeout).await?;
    let status = response.status();
    if !status.is_success() {
      let value: Value = response.json().await.unwrap_or(Value::Null);
      return Err(ResponseError::from_body(status, &value, "Download failed.").into());
    }
    // No copy of a download that can be hundreds of megabytes.
    let bytes = response.bytes().await.map_err(|error| {
      if error.is_timeout() {
        transport_error(&error, &self.base_url, false, self.transfer_timeout)
      } else {
        anyhow::Error::new(error).context("failed to read the download")
      }
    })?;
    Ok(Vec::from(bytes))
  }

  pub async fn upload_multipart(
    &self,
    path: &str,
    file_name: &str,
    bytes: Vec<u8>,
  ) -> Result<Value> {
    self
      .upload_backup_multipart(path, file_name, bytes, None)
      .await
  }

  pub async fn upload_backup_multipart(
    &self,
    path: &str,
    file_name: &str,
    bytes: Vec<u8>,
    master_key: Option<Vec<u8>>,
  ) -> Result<Value> {
    self
      .upload_backup_multipart_with_setup_token(path, file_name, bytes, master_key, None)
      .await
  }

  pub async fn upload_bootstrap_multipart(
    &self,
    path: &str,
    file_name: &str,
    bytes: Vec<u8>,
    master_key: Option<Vec<u8>>,
    setup_token: &str,
  ) -> Result<Value> {
    self
      .upload_backup_multipart_with_setup_token(
        path,
        file_name,
        bytes,
        master_key,
        Some(setup_token),
      )
      .await
  }

  async fn upload_backup_multipart_with_setup_token(
    &self,
    path: &str,
    file_name: &str,
    bytes: Vec<u8>,
    master_key: Option<Vec<u8>>,
    setup_token: Option<&str>,
  ) -> Result<Value> {
    let part = reqwest::multipart::Part::bytes(bytes)
      .file_name(file_name.to_string())
      .mime_str("application/octet-stream")?;
    // The setup token goes first and in a header: the server checks it
    // before it reads the file.
    let mut form = reqwest::multipart::Form::new();
    if let Some(setup_token) = setup_token {
      form = form.text("setup_token", setup_token.to_owned());
    }
    form = form.part("file", part);
    if let Some(key_bytes) = master_key {
      let key_part = reqwest::multipart::Part::bytes(key_bytes)
        .file_name("master.key")
        .mime_str("application/octet-stream")?;
      form = form.part("master_key", key_part);
    }
    let mut request = self
      .client
      .request(Method::POST, self.url(path)?)
      .multipart(form);
    if let Some(setup_token) = setup_token {
      request = request.header(api::bootstrap::SETUP_TOKEN_HEADER, setup_token);
    }
    if let Some(token) = self.active_token() {
      request = request.bearer_auth(token.as_str());
    }
    let response = self.send(request, false, self.transfer_timeout).await?;
    let status = response.status();
    let value: Value = response
      .json()
      .await
      .context("server returned an invalid JSON response")?;
    if !status.is_success() {
      return Err(ResponseError::from_body(status, &value, "Upload failed.").into());
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
  }

  pub(crate) fn credential_token(&self) -> Result<&str> {
    self
      .active_token()
      .map(|token| token.as_str())
      .context("Dopbase authentication is required")
  }

  /// The run cache for the credential in use.
  pub(crate) fn cache_slot(&self) -> &str {
    if self.on_fallback.load(Ordering::Relaxed) {
      LOGIN_CACHE_SLOT
    } else {
      &self.cache_slot
    }
  }

  fn active_token(&self) -> Option<&Zeroizing<String>> {
    if self.on_fallback.load(Ordering::Relaxed) {
      self.fallback.as_ref()
    } else {
      self.token.as_ref()
    }
  }
}

/// The client every request goes through. The total limit is set per
/// request in [`ApiClient::send`]; only connecting has a limit of its own.
fn http_client(
  base_url: &str,
  connect: Duration,
) -> Result<reqwest::Client> {
  let https_only = base_url.starts_with("https://");
  // Every request goes to `base_url` and redirects are off, so a plain HTTP
  // server never needs root certificates. Loading them from the macOS
  // keychain costs about 100 ms per command.
  Ok(
    reqwest::Client::builder()
      .user_agent(USER_AGENT)
      .connect_timeout(connect)
      .redirect(reqwest::redirect::Policy::none())
      .https_only(https_only)
      .tls_built_in_root_certs(https_only)
      .build()?,
  )
}

fn transport_error(
  error: &reqwest::Error,
  base_url: &str,
  classify_availability: bool,
  limit: Duration,
) -> anyhow::Error {
  // Connect first: reqwest marks a connect timeout as a timeout too, and
  // `limit` is the request's limit, not the connect limit that ran out.
  let message = if error.is_connect() {
    format!(
      "Could not connect to Dopbase at {base_url}.\n\
Check that the server is running and verify the active server with `dopbase status`."
    )
  } else if error.is_timeout() {
    format!(
      "Dopbase at {base_url} did not respond within {}.\n\
Check the network connection and that the server is running, then try again.",
      describe_limit(limit)
    )
  } else {
    format!(
      "The request to Dopbase at {base_url} failed before a response was received.\n\
Check DNS, TLS, proxy, and network settings, then try again."
    )
  };
  if classify_availability {
    return AvailabilityError {
      message,
      // True for a connect timeout too.
      timed_out: error.is_timeout(),
    }
    .into();
  }
  if connection_refused(error) {
    return UnreachableError { message }.into();
  }
  anyhow::anyhow!(message)
}

/// `30 seconds`, `1 second` or `15 minutes`.
pub(crate) fn describe_limit(limit: Duration) -> String {
  let seconds = limit.as_secs();
  let (count, unit) = if seconds >= 60 && seconds.is_multiple_of(60) {
    (seconds / 60, "minute")
  } else {
    (seconds, "second")
  };
  let plural = if count == 1 { "" } else { "s" };
  format!("{count} {unit}{plural}")
}

/// The address refused the connection, so nothing is listening there.
/// `is_connect` alone also covers DNS and TLS handshake failures, which say
/// nothing about whether a server is running.
fn connection_refused(error: &reqwest::Error) -> bool {
  if !error.is_connect() {
    return false;
  }
  let mut source = std::error::Error::source(error);
  while let Some(cause) = source {
    if cause
      .downcast_ref::<std::io::Error>()
      .is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused)
    {
      return true;
    }
    source = cause.source();
  }
  false
}

async fn read_limited_response(
  mut response: reqwest::Response,
  limit: u64,
  base_url: &str,
) -> Result<Vec<u8>> {
  if response
    .content_length()
    .is_some_and(|length| length > limit)
  {
    bail!("server runtime response exceeded the maximum allowed size");
  }
  let mut body = Vec::new();
  while let Some(chunk) = response.chunk().await.map_err(|error| AvailabilityError {
    message: format!(
      "The connection to Dopbase at {base_url} dropped before the full response arrived"
    ),
    timed_out: error.is_timeout(),
  })? {
    if body.len() as u64 + chunk.len() as u64 > limit {
      bail!("server runtime response exceeded the maximum allowed size");
    }
    body.extend_from_slice(&chunk);
  }
  Ok(body)
}
/// The credential for the active server, after checking that a server a
/// project file named may receive it.
pub fn credential(server: &ResolvedServer) -> Result<Credential> {
  trust::ensure(server)?;
  saved_credential(server)
}

/// The credential without the trust check, for showing status. Its token
/// must not be sent unless [`trust::is_trusted`] says so.
pub fn saved_credential(server: &ResolvedServer) -> Result<Credential> {
  let folder = server.project_file.as_ref().map(|file| file.folder.clone());
  credential_from_sources(
    env::var(ENV_TOKEN),
    folder,
    |folder| session::load_slot(server, Slot::Folder(folder)),
    || session::load(server),
  )
}

/// `DOPBASE_TOKEN`, then the token saved for `folder`, then your login.
#[doc(hidden)]
pub fn credential_from_sources<F, G>(
  environment: Result<String, env::VarError>,
  folder: Option<PathBuf>,
  folder_token: F,
  saved: G,
) -> Result<Credential>
where
  F: FnOnce(&std::path::Path) -> Result<Option<session::StoredSession>>,
  G: FnOnce() -> Result<Option<session::StoredSession>>,
{
  match environment {
    Ok(token) => {
      if token.is_empty() {
        bail!("DOPBASE_TOKEN is set but empty");
      }
      return Ok(Credential {
        token: Some(token),
        source: CredentialSource::Environment,
        ..Credential::default()
      });
    }
    Err(env::VarError::NotUnicode(_)) => bail!("DOPBASE_TOKEN contains invalid Unicode"),
    Err(env::VarError::NotPresent) => {}
  }
  if let Some(folder) = folder
    && let Some(stored) = folder_token(&folder)?
  {
    return Ok(Credential {
      token: Some(stored.token),
      source: CredentialSource::FolderToken,
      email: stored.email,
      folder: Some(folder),
      fallback: saved()?.map(|login| login.token),
    });
  }
  Ok(match saved()? {
    Some(session) => Credential {
      token: Some(session.token),
      source: CredentialSource::EncryptedSession,
      email: session.email,
      ..Credential::default()
    },
    None => Credential::default(),
  })
}

/// Whether DOPBASE_TOKEN is in use. It takes priority over any saved login,
/// so login and logout check it first. Empty and non-Unicode values fail the
/// same way they do in `credential_from_sources`.
#[doc(hidden)]
pub fn environment_token_set(environment: Result<String, env::VarError>) -> Result<bool> {
  match environment {
    Ok(token) if token.is_empty() => bail!("DOPBASE_TOKEN is set but empty"),
    Ok(_) => Ok(true),
    Err(env::VarError::NotUnicode(_)) => bail!("DOPBASE_TOKEN contains invalid Unicode"),
    Err(env::VarError::NotPresent) => Ok(false),
  }
}

pub fn validate_runner_token(token: &str) -> Result<()> {
  use crate::constants::tokens::RUNNER_TOKEN_PREFIX;

  let encoded = token
    .strip_prefix(RUNNER_TOKEN_PREFIX)
    .context("Enter a Dopbase runner token beginning with dbs_.")?;
  if encoded.len() != 43
    || encoded
      .bytes()
      .any(|byte| !(byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
  {
    bail!("Enter a valid Dopbase runner token.");
  }
  Ok(())
}

/// Where a new sign-in is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveTo {
  /// Your login for the server, used in every folder.
  Login,
  /// A token for the project folder the command runs in, used only there.
  Folder,
}

pub fn save_to(
  server: &ResolvedServer,
  destination: SaveTo,
  token: &str,
  email: Option<&str>,
) -> Result<()> {
  match destination {
    SaveTo::Login => save_credential(server, token, email),
    SaveTo::Folder => save_folder_credential(server, token, email),
  }
}

pub fn save_credential(
  server: &ResolvedServer,
  token: &str,
  email: Option<&str>,
) -> Result<()> {
  session::save(server, token, email)
}
pub fn remove_credential(server: &ResolvedServer) -> Result<bool> {
  session::remove(server)
}

/// Saves `token` for the project folder the command runs in.
pub fn save_folder_credential(
  server: &ResolvedServer,
  token: &str,
  email: Option<&str>,
) -> Result<()> {
  let file = server
    .project_file
    .as_ref()
    .context("no project file applies here, so there is no folder to save a token for")?;
  session::save_slot(server, Slot::Folder(&file.folder), token, email)
}
pub async fn login(
  server: &ResolvedServer,
  save: Option<SaveTo>,
) -> Result<ApiClient> {
  if !io::stdin().is_terminal() {
    bail!("interactive login requires a terminal. Set DOPBASE_TOKEN for automation");
  }
  let (email, password) = prompt_login(server).await?;
  let client = ApiClient::new(server, None)?;
  let request = client.request(
    Method::POST,
    api::auth::LOGIN,
    Some(json!({"email":email,"password":password.as_str(),"sessionKind":"cli"})),
  );
  let data = tokio::select! {
    result = request => result?,
    signal = tokio::signal::ctrl_c() => {
      signal?;
      return Err(CliCancelled::Login.into());
    }
  };
  let token = data
    .get("token")
    .and_then(Value::as_str)
    .context("login response did not contain a token")?
    .to_owned();
  let email = data
    .get("email")
    .and_then(Value::as_str)
    .context("login response did not contain an email")?;
  if let Some(save) = save {
    save_to(server, save, &token, Some(email))?;
  }
  ApiClient::new(server, Some(token))
}

/// Sign in the way the server prefers. Browser approval wins once single
/// sign-on is on or password login is off; servers that predate the methods
/// endpoint keep the password prompt.
pub async fn interactive_login(
  server: &ResolvedServer,
  save: Option<SaveTo>,
) -> Result<ApiClient> {
  if !io::stdin().is_terminal() {
    bail!("interactive login requires a terminal. Set DOPBASE_TOKEN for automation");
  }
  if prefers_browser_login(server).await? {
    browser_login(server, false, save).await
  } else {
    login(server, save).await
  }
}

/// A server that answers without the methods route predates it, so it gets
/// the password prompt. A server that doesn't answer at all is an error:
/// asking for a password would hide that it is down.
async fn prefers_browser_login(server: &ResolvedServer) -> Result<bool> {
  let client = ApiClient::new(server, None)?;
  match client.request(Method::GET, api::auth::METHODS, None).await {
    Ok(methods) => Ok(
      methods.get("password").and_then(Value::as_bool) == Some(false)
        || methods.get("sso").is_some_and(|sso| !sso.is_null()),
    ),
    Err(error) if response_status(&error).is_some() => Ok(false),
    Err(error) => Err(error),
  }
}

/// Sign in by approving a short code in the Admin UI. The terminal never
/// handles a password, and the browser never receives the CLI token.
pub async fn browser_login(
  server: &ResolvedServer,
  open_browser: bool,
  save: Option<SaveTo>,
) -> Result<ApiClient> {
  let client = ApiClient::new(server, None)?;
  let session = browser_approval(
    &client,
    BrowserApproval::Login,
    open_browser,
    CliCancelled::Login,
  )
  .await?;
  let token = session
    .get("token")
    .and_then(Value::as_str)
    .context("login response did not contain a token")?
    .to_owned();
  let email = session
    .get("email")
    .and_then(Value::as_str)
    .context("login response did not contain an email")?;
  if let Some(save) = save {
    save_to(server, save, &token, Some(email))?;
  }
  ApiClient::new(server, Some(token))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BrowserApproval {
  /// Sign a new CLI session in.
  Login,
  /// Confirm the signed-in CLI session, for accounts that cannot use a
  /// password. `has_password` only changes the wording.
  Confirmation { has_password: bool },
}

/// Print a code, open the approval page, and wait until the request is
/// approved in the Admin UI. Returns the issued session for a login and
/// `null` for a confirmation.
async fn browser_approval(
  client: &ApiClient,
  approval: BrowserApproval,
  open_browser: bool,
  cancelled: CliCancelled,
) -> Result<Value> {
  let purpose = match approval {
    BrowserApproval::Login => "login",
    BrowserApproval::Confirmation { .. } => "reauth",
  };
  let device = client
    .request(
      Method::POST,
      api::auth::CLI_DEVICE,
      Some(json!({"hostname":local_hostname(),"client":client_name(),"purpose":purpose})),
    )
    .await?;
  let field = |name: &str| {
    device
      .get(name)
      .and_then(Value::as_str)
      .with_context(|| format!("login response did not contain {name}"))
  };
  let device_code = Zeroizing::new(field("deviceCode")?.to_owned());
  let user_code = field("userCode")?;
  let approval_url = field("verificationUriComplete")?;
  let interval = device.get("interval").and_then(Value::as_u64).unwrap_or(5);
  let expires_in = device
    .get("expiresIn")
    .and_then(Value::as_u64)
    .unwrap_or(600);

  let (title, action) = match approval {
    BrowserApproval::Login => ("Dopbase login", "Approve this login in the Admin UI"),
    BrowserApproval::Confirmation {
      has_password: false,
    } => (
      "Confirm plaintext access",
      "This account has no password, so confirm in the Admin UI",
    ),
    BrowserApproval::Confirmation { has_password: true } => (
      "Confirm plaintext access",
      "Password confirmation is turned off for this account, so confirm in the Admin UI",
    ),
  };
  eprintln!(
    "{title}\nServer: {}\n\n{action}. Copy this link into a browser where you can sign in to Dopbase:\n\n    {approval_url}\n\nThen check that the page shows this code:\n\n    {user_code}\n",
    client.base_url
  );
  if open_browser {
    if webbrowser::open(approval_url).is_ok() {
      eprintln!("Opened the link in your browser.\n");
    } else {
      eprintln!("Could not open a browser. Copy the link above instead.\n");
    }
  }
  eprintln!("Waiting for approval. Press Ctrl+C to cancel.");

  tokio::select! {
    result = poll_device_login(client, &device_code, interval, expires_in) => result,
    signal = tokio::signal::ctrl_c() => {
      signal?;
      // Best effort: the code expires on its own if this does not arrive.
      let cancel = client.request(
        Method::POST,
        api::auth::CLI_CANCEL,
        Some(json!({"deviceCode":device_code.as_str()})),
      );
      let _ = tokio::time::timeout(Duration::from_secs(2), cancel).await;
      Err(cancelled.into())
    }
  }
}

async fn poll_device_login(
  client: &ApiClient,
  device_code: &str,
  mut interval: u64,
  expires_in: u64,
) -> Result<Value> {
  let deadline = tokio::time::Instant::now() + Duration::from_secs(expires_in + interval);
  loop {
    tokio::time::sleep(Duration::from_secs(interval)).await;
    if tokio::time::Instant::now() > deadline {
      bail!("the login request expired before it was approved. Run `dopbase login` again");
    }
    let mut data = client
      .request(
        Method::POST,
        api::auth::CLI_TOKEN,
        Some(json!({"deviceCode":device_code})),
      )
      .await?;
    match data.get("status").and_then(Value::as_str) {
      // A confirmation has no session to return.
      Some("approved") => {
        return Ok(
          data
            .get_mut("session")
            .map(Value::take)
            .unwrap_or(Value::Null),
        );
      }
      // RFC 8628: back off by five seconds each time the server asks.
      Some("slowDown") => interval += 5,
      Some("pending") => {}
      _ => bail!("server returned an unknown login status"),
    }
  }
}

/// Shown on the approval page, such as `dopbase 0.2.0 on macOS`.
fn client_name() -> String {
  let os = match env::consts::OS {
    "macos" => "macOS",
    "linux" => "Linux",
    "windows" => "Windows",
    other => other,
  };
  format!("dopbase {} on {os}", env!("CARGO_PKG_VERSION"))
}

pub(crate) fn local_hostname() -> Option<String> {
  #[cfg(unix)]
  {
    nix::unistd::gethostname()
      .ok()
      .and_then(|name| name.into_string().ok())
  }
  #[cfg(not(unix))]
  {
    env::var("COMPUTERNAME").ok()
  }
}

async fn prompt_login(server: &ResolvedServer) -> Result<(String, Zeroizing<String>)> {
  let server_url = server.url.clone();
  let mut prompt = tokio::task::spawn_blocking(move || prompt_credentials(&server_url));
  tokio::select! {
    result = &mut prompt => result.context("login prompt task failed")?,
    signal = tokio::signal::ctrl_c() => {
      signal?;
      let _ = tokio::time::timeout(Duration::from_millis(250), &mut prompt).await;
      Err(CliCancelled::Login.into())
    }
  }
}

fn prompt_credentials(server_url: &str) -> Result<(String, Zeroizing<String>)> {
  eprintln!("Dopbase login\nServer: {server_url}\n");
  let email = prompt::email("Email:", CliCancelled::Login)?;
  let password = prompt::password("Password:", false, CliCancelled::Login)?;
  Ok((email, password))
}

pub fn normalize_login_email(value: &str) -> Result<String> {
  crate::modules::common::validate_email(value)
    .map_err(|_| anyhow::anyhow!("Enter a valid email address."))
}
pub(crate) enum HumanClient {
  Existing(ApiClient),
  NewlyAuthenticated(ApiClient),
  /// A personal token. It has no session to check or confirm; the server
  /// decides what it reaches.
  PersonalToken(ApiClient),
}

/// Personal tokens, and the agent tokens that became personal tokens.
pub(crate) fn is_personal_token(token: &str) -> bool {
  use crate::constants::tokens::{AGENT_TOKEN_PREFIX, PERSONAL_TOKEN_PREFIX};
  token.starts_with(PERSONAL_TOKEN_PREFIX) || token.starts_with(AGENT_TOKEN_PREFIX)
}

pub(crate) async fn acquire_human_client(server: &ResolvedServer) -> Result<HumanClient> {
  acquire_human_client_with_credential(server, credential(server)?).await
}

async fn acquire_human_client_with_credential(
  server: &ResolvedServer,
  credential: Credential,
) -> Result<HumanClient> {
  let Credential {
    token,
    source,
    fallback,
    ..
  } = credential;
  if let Some(token) = token {
    if is_personal_token(&token) {
      let client = ApiClient::for_credential(
        server,
        Credential {
          token: Some(token),
          source,
          fallback,
          ..Credential::default()
        },
      )?;
      return Ok(HumanClient::PersonalToken(client));
    }
    let client = ApiClient::new(server, Some(token))?;
    let refused = match client.request(Method::GET, api::auth::SESSION, None).await {
      Ok(_) => return Ok(HumanClient::Existing(client)),
      // Only a refused credential leads to signing in again. A server that
      // is down or failing is reported as that.
      Err(error) => match refused_status(&error) {
        Some(status) => status,
        None => return Err(error),
      },
    };
    // A folder token that can't act for a person, such as a runner token,
    // steps aside for your login before anything asks you to sign in.
    if source == CredentialSource::FolderToken
      && let Some(login) = fallback
    {
      eprintln!("Dopbase: this project's token can't do that, so your login is used instead.");
      return Box::pin(acquire_human_client_with_credential(
        server,
        Credential {
          token: Some(login),
          source: CredentialSource::EncryptedSession,
          ..Credential::default()
        },
      ))
      .await;
    }
    if source == CredentialSource::Environment || !io::stdin().is_terminal() {
      bail!(refused_credential(source, refused));
    }
  }
  // A new sign-in is saved as your login, never over a folder's token.
  interactive_login(server, Some(SaveTo::Login))
    .await
    .map(HumanClient::NewlyAuthenticated)
}

pub async fn human_client(server: &ResolvedServer) -> Result<ApiClient> {
  Ok(match acquire_human_client(server).await? {
    HumanClient::Existing(client)
    | HumanClient::NewlyAuthenticated(client)
    | HumanClient::PersonalToken(client) => client,
  })
}

pub(crate) async fn metadata_client(server: &ResolvedServer) -> Result<ApiClient> {
  human_client(server).await
}

impl HumanClient {
  pub(crate) fn client(&self) -> &ApiClient {
    match self {
      Self::Existing(client) | Self::NewlyAuthenticated(client) | Self::PersonalToken(client) => {
        client
      }
    }
  }

  pub(crate) async fn confirm_plaintext_access(self) -> Result<ApiClient> {
    match self {
      HumanClient::NewlyAuthenticated(client) | HumanClient::PersonalToken(client) => Ok(client),
      HumanClient::Existing(client) => {
        // Older servers omit the field; they only know passwords.
        let session = client
          .request(Method::GET, api::auth::SESSION, None)
          .await?;
        let password_confirmation = session
          .get("passwordConfirmation")
          .and_then(Value::as_bool)
          .unwrap_or(true);
        if !password_confirmation {
          if session.get("ssoConfirmation").is_some_and(Value::is_string) {
            let has_password = session
              .get("hasPassword")
              .and_then(Value::as_bool)
              .unwrap_or(false);
            browser_approval(
              &client,
              BrowserApproval::Confirmation { has_password },
              false,
              CliCancelled::PasswordConfirmation,
            )
            .await?;
            return Ok(client);
          }
          bail!(
            "this account cannot confirm plaintext access: it has no password and no single sign-on link. Set a password in the Admin UI"
          );
        }
        let password = prompt_password_confirmation().await?;
        let request = client.request(
          Method::POST,
          api::auth::REAUTHENTICATE,
          Some(json!({"password":password.as_str()})),
        );
        tokio::select! {
          result = request => { result?; }
          signal = tokio::signal::ctrl_c() => {
            signal?;
            return Err(CliCancelled::PasswordConfirmation.into());
          }
        }
        Ok(client)
      }
    }
  }
}

pub async fn recently_authenticated_client(server: &ResolvedServer) -> Result<ApiClient> {
  let credential = credential(server)?;
  if credential.token.as_deref().is_some_and(is_personal_token) {
    return authenticated_client(server, credential);
  }
  if !io::stdin().is_terminal() {
    bail!(
      "interactive password confirmation is required for plaintext secret access. Run this in a terminal, or set DOPBASE_TOKEN to a personal token"
    );
  }
  acquire_human_client(server)
    .await?
    .confirm_plaintext_access()
    .await
}

pub(crate) async fn export_client(server: &ResolvedServer) -> Result<ApiClient> {
  use crate::constants::tokens::RUNNER_TOKEN_PREFIX;

  let credential = credential(server)?;
  match credential.token.as_deref() {
    Some(token) if token.starts_with(RUNNER_TOKEN_PREFIX) => {
      validate_runner_token(token)?;
      return authenticated_client(server, credential);
    }
    // The server checks the token reaches values.
    Some(token) if is_personal_token(token) => {
      return authenticated_client(server, credential);
    }
    _ => {}
  }
  if !io::stdin().is_terminal() {
    bail!(
      "interactive password confirmation is required for plaintext secret access. Run this in a terminal, or set DOPBASE_TOKEN to a runner or personal token"
    );
  }
  acquire_human_client_with_credential(server, credential)
    .await?
    .confirm_plaintext_access()
    .await
}

pub(crate) async fn ensure_recent_authentication(client: &ApiClient) -> Result<()> {
  let session = client
    .request(Method::GET, api::auth::SESSION, None)
    .await?;
  let recent = session
    .get("recentAuthentication")
    .and_then(Value::as_bool)
    .context("session response did not contain recent-authentication status")?;
  if recent {
    return Ok(());
  }
  if !io::stdin().is_terminal() {
    bail!(
      "recent human authentication is required. Run this command in a terminal to confirm your password"
    );
  }
  let password = prompt_password_confirmation().await?;
  client
    .request(
      Method::POST,
      api::auth::REAUTHENTICATE,
      Some(json!({"password":password.as_str()})),
    )
    .await?;
  Ok(())
}

async fn prompt_password_confirmation() -> Result<Zeroizing<String>> {
  eprintln!("Password confirmation required.");
  let mut prompt = tokio::task::spawn_blocking(|| {
    prompt::password("Password:", false, CliCancelled::PasswordConfirmation)
  });
  tokio::select! {
    result = &mut prompt => result.context("password confirmation prompt task failed")?,
    signal = tokio::signal::ctrl_c() => {
      signal?;
      let _ = tokio::time::timeout(Duration::from_millis(250), &mut prompt).await;
      Err(CliCancelled::PasswordConfirmation.into())
    }
  }
}
pub async fn any_authenticated_client(server: &ResolvedServer) -> Result<ApiClient> {
  let credential = credential(server)?;
  authenticated_client(server, credential)
}

#[doc(hidden)]
pub fn authenticated_client(
  server: &ResolvedServer,
  credential: Credential,
) -> Result<ApiClient> {
  if credential.token.is_some() {
    return ApiClient::for_credential(server, credential);
  }
  bail!("Dopbase authentication is required. Run `dopbase login` first or set DOPBASE_TOKEN.")
}
