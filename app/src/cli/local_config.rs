use super::project_config::{self, ProjectFile};
use crate::{
  config::{client_config_path, ensure_data_dir},
  constants::{
    config::{
      DEFAULT_PUBLIC_URL, ENV_LEGACY_SERVER_URL, ENV_RUN_ENVIRONMENT, ENV_SERVER,
      LEGACY_CLIENT_CONFIG_FILENAME,
    },
    tokens::ENVIRONMENT_ID_PREFIX,
  },
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
  env, fmt, fs,
  io::ErrorKind,
  path::{Path, PathBuf},
};
use url::{Host, ParseError, Url};

const CLIENT_CONFIG_VERSION: u32 = 2;
const LEGACY_CLIENT_CONFIG_VERSION: u32 = 1;

/// The client settings in `dopbase.toml`. Unknown keys are refused, so a key
/// from the old `config.toml` can't be ignored without anyone noticing.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClientConfig {
  #[serde(default = "version")]
  pub version: u32,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub server: Option<String>,
  /// The project a bare environment name belongs to. Like `environment`,
  /// it is ignored while another server is active.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub project: Option<String>,
  /// The environment commands use when none is given. It belongs to
  /// `server` (the localhost default when that is unset) and is ignored
  /// while any other server is active.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub environment: Option<String>,
}
impl Default for ClientConfig {
  fn default() -> Self {
    Self {
      version: CLIENT_CONFIG_VERSION,
      server: None,
      project: None,
      environment: None,
    }
  }
}
impl ClientConfig {
  fn has_settings(&self) -> bool {
    self.server.is_some() || self.project.is_some() || self.environment.is_some()
  }

  /// The server this file saves, which its `environment` belongs to.
  fn saved_server(&self) -> Result<String> {
    self
      .server
      .as_deref()
      .map_or_else(|| Ok(DEFAULT_PUBLIC_URL.to_owned()), normalize)
  }
}
#[derive(Clone, Copy, Debug)]
pub enum ServerSource {
  Argument,
  Environment,
  /// A project file in this folder or one above it.
  Project,
  Config,
  Default,
}
impl ServerSource {
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Argument => "argument",
      Self::Environment => "environment",
      Self::Project => "project",
      Self::Config => "config",
      Self::Default => "default",
    }
  }
}
pub struct ResolvedServer {
  pub url: String,
  pub source: ServerSource,
  pub config_path: PathBuf,
  pub config: ClientConfig,
  /// The project file that applies to the folder the command runs in.
  pub project_file: Option<ProjectFile>,
}

/// Where the environment a command uses came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvironmentOrigin {
  Argument,
  /// `DOPBASE_ENV`.
  Variable,
  /// The project file's `branches` entry for this git branch.
  Branch(String),
  /// The project file's `environment`.
  ProjectFile(PathBuf),
  /// The global `dopbase.toml`.
  GlobalFile(PathBuf),
}
impl fmt::Display for EnvironmentOrigin {
  fn fmt(
    &self,
    formatter: &mut fmt::Formatter<'_>,
  ) -> fmt::Result {
    match self {
      Self::Argument => formatter.write_str("argument"),
      Self::Variable => formatter.write_str(ENV_RUN_ENVIRONMENT),
      Self::Branch(branch) => write!(formatter, "branch {branch}"),
      Self::ProjectFile(path) | Self::GlobalFile(path) => write!(formatter, "{}", path.display()),
    }
  }
}

/// An environment reference and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentSelection {
  pub reference: String,
  pub origin: EnvironmentOrigin,
}
impl EnvironmentSelection {
  /// Whether it came from a file, so a missing environment means a stale
  /// setting rather than a typo on the command line.
  pub fn is_saved(&self) -> bool {
    !matches!(
      self.origin,
      EnvironmentOrigin::Argument | EnvironmentOrigin::Variable
    )
  }
}

impl ResolvedServer {
  /// The project bare environment names belong to: the project file's,
  /// then the global file's while its server is the active one.
  pub fn project(&self) -> Option<&str> {
    self
      .project_file
      .as_ref()
      .and_then(|file| file.settings.project.as_deref())
      .or_else(|| {
        self
          .config
          .project
          .as_deref()
          .filter(|_| self.uses_saved_server())
      })
  }

  /// `reference` with the project in front when it is a bare name, so
  /// `staging` means `payment-service/staging`. IDs and full references
  /// are left alone.
  pub fn qualify(
    &self,
    reference: &str,
  ) -> String {
    match self.project() {
      Some(project)
        if !reference.contains('/') && !reference.starts_with(ENVIRONMENT_ID_PREFIX) =>
      {
        format!("{project}/{reference}")
      }
      _ => reference.to_owned(),
    }
  }

  /// The environment a command uses when none is passed: the git branch's
  /// entry in the project file, then the project file's `environment`, then
  /// the global one while its server is the active one.
  pub fn default_environment(&self) -> Option<EnvironmentSelection> {
    self.project_environment().or_else(|| {
      self
        .global_environment()
        .map(|reference| EnvironmentSelection {
          reference: self.qualify(reference),
          origin: EnvironmentOrigin::GlobalFile(self.config_path.clone()),
        })
    })
  }

  /// The environment the project file picks, without the global default.
  /// A runner token checks against this one only: the global default
  /// belongs to the person, not the repository.
  pub fn project_environment(&self) -> Option<EnvironmentSelection> {
    let file = self.project_file.as_ref()?;
    if let Some((branch, environment)) = file.branch_environment() {
      return Some(EnvironmentSelection {
        reference: self.qualify(environment),
        origin: EnvironmentOrigin::Branch(branch),
      });
    }
    file
      .settings
      .environment
      .as_deref()
      .map(|environment| EnvironmentSelection {
        reference: self.qualify(environment),
        origin: EnvironmentOrigin::ProjectFile(file.path.clone()),
      })
  }

  /// The global file's environment while its server is the active one.
  pub fn global_environment(&self) -> Option<&str> {
    self
      .config
      .environment
      .as_deref()
      .filter(|_| self.uses_saved_server())
  }

  /// The environment for a command: `argument`, then `DOPBASE_ENV`, then
  /// the default.
  pub fn environment(
    &self,
    argument: Option<String>,
  ) -> Result<EnvironmentSelection> {
    let selection = select_environment(
      argument,
      env::var(ENV_RUN_ENVIRONMENT),
      self.default_environment(),
    )?;
    Ok(EnvironmentSelection {
      reference: self.qualify(&selection.reference),
      origin: selection.origin,
    })
  }

  fn uses_saved_server(&self) -> bool {
    self
      .config
      .saved_server()
      .is_ok_and(|saved| saved == self.url)
  }
}

/// `argument`, then `DOPBASE_ENV`, then `default`.
pub fn select_environment(
  argument: Option<String>,
  variable: Result<String, env::VarError>,
  default: Option<EnvironmentSelection>,
) -> Result<EnvironmentSelection> {
  if let Some(reference) = argument {
    return Ok(EnvironmentSelection {
      reference,
      origin: EnvironmentOrigin::Argument,
    });
  }
  match variable {
    Ok(reference) if reference.is_empty() => bail!("{ENV_RUN_ENVIRONMENT} is set but empty"),
    Ok(reference) => {
      return Ok(EnvironmentSelection {
        reference,
        origin: EnvironmentOrigin::Variable,
      });
    }
    Err(env::VarError::NotUnicode(_)) => bail!("{ENV_RUN_ENVIRONMENT} contains invalid Unicode"),
    Err(env::VarError::NotPresent) => {}
  }
  default.context(
    "No default environment is set. Pass ENVIRONMENT_REF, add \"environment\" to a dopbase.json project file, or set one with: dopbase env default <ENVIRONMENT_REF>",
  )
}

/// Resolves the server for a command run in the current folder.
pub fn resolve(
  argument: Option<&str>,
  data_dir: Option<&Path>,
) -> Result<ResolvedServer> {
  let folder = env::current_dir().ok();
  resolve_in(argument, data_dir, folder.as_deref())
}

/// [`resolve`] for a command run in `folder`. Without a folder no project
/// file applies.
pub fn resolve_in(
  argument: Option<&str>,
  data_dir: Option<&Path>,
  folder: Option<&Path>,
) -> Result<ResolvedServer> {
  if env::var_os(ENV_LEGACY_SERVER_URL).is_some() {
    bail!(
      "{ENV_LEGACY_SERVER_URL} was renamed to {ENV_SERVER}. Set {ENV_SERVER} instead and unset {ENV_LEGACY_SERVER_URL}"
    );
  }
  let path = client_config_path(data_dir)?;
  if let Some(migration) = migrate_legacy(&path)? {
    eprintln!("Dopbase: {migration}");
  }
  let config = read(&path)?;
  if config.version != CLIENT_CONFIG_VERSION {
    bail!(
      "unsupported client configuration version {} in {}",
      config.version,
      path.display()
    );
  }
  let project_file = match folder {
    Some(folder) => project_config::find(folder, &path)?,
    None => None,
  };
  if let Some(ignored) = project_file
    .as_ref()
    .and_then(|file| file.ignored.as_ref().map(|ignored| (ignored, &file.path)))
  {
    eprintln!(
      "Dopbase warning: ignoring {} because {} is in the same folder.",
      ignored.0.display(),
      ignored.1.display()
    );
  }
  let project_server = project_file
    .as_ref()
    .and_then(|file| file.settings.server.as_deref());
  let (url, source) = if let Some(value) = argument {
    (normalize(value)?, ServerSource::Argument)
  } else if let Ok(value) = env::var(ENV_SERVER) {
    (normalize(&value)?, ServerSource::Environment)
  } else if let Some(value) = project_server {
    let url = normalize(value).with_context(|| {
      format!(
        "invalid server in {}",
        project_file
          .as_ref()
          .map_or_else(String::new, |file| file.path.display().to_string())
      )
    })?;
    (url, ServerSource::Project)
  } else if let Some(value) = &config.server {
    (normalize(value)?, ServerSource::Config)
  } else {
    (DEFAULT_PUBLIC_URL.into(), ServerSource::Default)
  };
  Ok(ResolvedServer {
    url,
    source,
    config_path: path,
    config,
    project_file,
  })
}
pub fn read(path: &Path) -> Result<ClientConfig> {
  let text = match fs::read_to_string(path) {
    Ok(text) => text,
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(ClientConfig::default()),
    Err(error) => return Err(error).with_context(|| format!("failed to read {}", path.display())),
  };
  toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))
}

/// `config.toml` as Dopbase wrote it before the file became `dopbase.toml`.
#[derive(Deserialize)]
struct LegacyConfig {
  #[serde(default = "legacy_version")]
  version: u32,
  server_url: Option<String>,
  default_environment: Option<LegacyDefaultEnvironment>,
}
#[derive(Debug, Deserialize)]
struct LegacyDefaultEnvironment {
  server_url: String,
  environment_id: String,
}

/// What moving `config.toml` to `dopbase.toml` did, for a one-line notice.
#[derive(Debug)]
pub struct Migration {
  from: PathBuf,
  to: PathBuf,
  /// A default saved for a server other than the saved one. The new file
  /// keeps one environment, tied to its own server, so it can't follow.
  dropped: Option<LegacyDefaultEnvironment>,
}
impl fmt::Display for Migration {
  fn fmt(
    &self,
    formatter: &mut fmt::Formatter<'_>,
  ) -> fmt::Result {
    write!(
      formatter,
      "moved {} to {}.",
      self.from.display(),
      self.to.display()
    )?;
    if let Some(dropped) = &self.dropped {
      write!(
        formatter,
        " Dropped default environment {} saved for {}. Set it again with `dopbase env default` while connected to that server.",
        dropped.environment_id, dropped.server_url
      )?;
    }
    Ok(())
  }
}

/// Moves the old `config.toml` beside `path` into `path`, once. The new file
/// is written before the old one is deleted, so a failure leaves the old
/// settings in place to try again.
pub fn migrate_legacy(path: &Path) -> Result<Option<Migration>> {
  let legacy_path = path.with_file_name(LEGACY_CLIENT_CONFIG_FILENAME);
  let text = match fs::read_to_string(&legacy_path) {
    Ok(text) => text,
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
    Err(error) => {
      return Err(error).with_context(|| format!("failed to read {}", legacy_path.display()));
    }
  };
  let legacy: LegacyConfig =
    toml::from_str(&text).with_context(|| format!("failed to parse {}", legacy_path.display()))?;
  if legacy.version != LEGACY_CLIENT_CONFIG_VERSION {
    bail!(
      "unsupported client configuration version {} in {}",
      legacy.version,
      legacy_path.display()
    );
  }
  let holds_settings = legacy.server_url.is_some() || legacy.default_environment.is_some();
  // An old file with only examples in it, such as the reference an older
  // server wrote again after a downgrade, has nothing to move.
  if holds_settings && read(path)?.has_settings() {
    bail!(
      "Both {} and {} hold client settings. Copy what you need into {} and delete {}",
      legacy_path.display(),
      path.display(),
      path.display(),
      legacy_path.display()
    );
  }
  let mut config = ClientConfig {
    server: legacy.server_url,
    ..ClientConfig::default()
  };
  let saved_server = config.saved_server().ok();
  let mut dropped = None;
  if let Some(default) = legacy.default_environment {
    let belongs_here = normalize(&default.server_url).ok() == saved_server;
    if belongs_here && saved_server.is_some() {
      config.environment = Some(default.environment_id);
    } else {
      dropped = Some(default);
    }
  }
  if config.has_settings() {
    write(path, &config)?;
  } else if !path.exists() {
    write_reference(path)?;
  }
  fs::remove_file(&legacy_path)
    .with_context(|| format!("failed to remove {}", legacy_path.display()))?;
  Ok(Some(Migration {
    from: legacy_path,
    to: path.to_path_buf(),
    dropped,
  }))
}

/// Saves `environment` as the default for the active server. The file keeps
/// one default, tied to its `server`, so a default for a server that came
/// from `--server` or `DOPBASE_SERVER` saves that server too. Returns
/// whether the saved server changed. `client connect` can't do it instead:
/// it refuses while `DOPBASE_SERVER` is set.
pub fn save_default_environment(
  server: &ResolvedServer,
  project: &str,
  environment: &str,
) -> Result<bool> {
  let saved = server.config.saved_server().ok();
  let moves_server = saved.as_deref() != Some(server.url.as_str());
  let config = ClientConfig {
    server: if moves_server {
      Some(server.url.clone())
    } else {
      server.config.server.clone()
    },
    project: Some(project.into()),
    environment: Some(environment.into()),
    ..server.config.clone()
  };
  write(&server.config_path, &config)?;
  Ok(moves_server)
}

pub fn clear_default_environment(server: &ResolvedServer) -> Result<bool> {
  if server.global_environment().is_none() {
    return Ok(false);
  }
  let config = ClientConfig {
    project: None,
    environment: None,
    ..server.config.clone()
  };
  write(&server.config_path, &config)?;
  Ok(true)
}
fn reference() -> String {
  include_str!("dopbase.toml").replace("{{PUBLIC_URL}}", DEFAULT_PUBLIC_URL)
}

fn write_reference(path: &Path) -> Result<()> {
  if let Some(parent) = path.parent() {
    ensure_data_dir(parent)?;
  }
  crate::utils::private_file::write(path, reference().as_bytes(), true)
}

/// Writes the commented reference when `path` is missing, after moving an
/// old `config.toml` into it.
pub(crate) fn ensure_reference_file(path: &Path) -> Result<Option<Migration>> {
  let migration = migrate_legacy(path)?;
  crate::utils::private_file::write_if_missing(path, reference().as_bytes())?;
  Ok(migration)
}

pub fn write(
  path: &Path,
  config: &ClientConfig,
) -> Result<()> {
  if let Some(parent) = path.parent() {
    ensure_data_dir(parent)?;
  }
  let text = format!(
    "{}\n# Saved client settings\n{}",
    reference(),
    toml::to_string_pretty(config)?
  );
  crate::utils::private_file::write(path, text.as_bytes(), true)
}
pub fn normalize(value: &str) -> Result<String> {
  if value != value.trim() {
    bail!(invalid_server_address(value));
  }
  let mut url = Url::parse(value).map_err(|error| {
    if error == ParseError::InvalidPort {
      invalid_server_port()
    } else {
      invalid_server_address(value)
    }
  })?;
  if !matches!(url.scheme(), "http" | "https") {
    bail!(
      "The server address must use http:// or https://. For example: https://dopbase.example.com"
    );
  }
  if !url.username().is_empty() || url.password().is_some() {
    bail!("server URL must not contain credentials");
  }
  validate_host(value, &url)?;
  if url.query().is_some() || url.fragment().is_some() {
    bail!("server URL must not contain a query or fragment");
  }
  if url.port() == Some(0) {
    bail!(invalid_server_port());
  }
  let path = url.path().trim_end_matches('/').to_owned();
  url.set_path(&path);
  Ok(url.to_string().trim_end_matches('/').to_owned())
}

pub fn normalize_connect_target(value: &str) -> Result<String> {
  if value != value.trim() || value.is_empty() {
    bail!(invalid_server_address(value));
  }
  if value.contains("://") {
    return normalize(value);
  }

  if let Ok(ip) = value.parse::<std::net::IpAddr>() {
    return normalize(&match ip {
      std::net::IpAddr::V4(ip) => format!("http://{ip}"),
      std::net::IpAddr::V6(ip) => format!("http://[{ip}]"),
    });
  }

  match Url::parse(&format!("http://{value}")) {
    Ok(url) => {
      if matches!(url.host(), Some(Host::Ipv4(_) | Host::Ipv6(_)))
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
      {
        return normalize(url.as_str());
      }
      if matches!(url.host(), Some(Host::Domain(host)) if valid_domain(host)) {
        bail!(
          "Server domains must include http:// or https://. For example: https://dopbase.example.com"
        );
      }
    }
    Err(ParseError::InvalidPort) => bail!(invalid_server_port()),
    Err(_) => {}
  }

  bail!(invalid_server_address(value))
}

fn validate_host(
  value: &str,
  url: &Url,
) -> Result<()> {
  match url.host() {
    Some(Host::Domain("localhost")) | Some(Host::Ipv4(_) | Host::Ipv6(_)) => Ok(()),
    Some(Host::Domain(host)) if valid_domain(host) => Ok(()),
    _ => bail!(invalid_server_address(value)),
  }
}

fn valid_domain(host: &str) -> bool {
  host.len() <= 253
    && host.contains('.')
    && host.split('.').all(|label| {
      !label.is_empty()
        && label.len() <= 63
        && label
          .bytes()
          .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && label
          .as_bytes()
          .first()
          .is_some_and(u8::is_ascii_alphanumeric)
        && label
          .as_bytes()
          .last()
          .is_some_and(u8::is_ascii_alphanumeric)
    })
}

/// Drops everything up to the last `@`, so a rejected address can be echoed,
/// often into a CI log, without its password. A password may hold `/`, `?`
/// or `#` unencoded, so the cut doesn't stop at the authority.
fn without_credentials(value: &str) -> String {
  let Some(at) = value.rfind('@') else {
    return value.to_owned();
  };
  let scheme = value
    .find("://")
    .filter(|&index| index < at)
    .filter(|&index| {
      let scheme = value[..index].trim_start();
      !scheme.is_empty()
        && scheme
          .bytes()
          .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    })
    .map_or(0, |index| index + 3);
  format!("{}{}", &value[..scheme], &value[at + 1..])
}

fn invalid_server_address(value: &str) -> anyhow::Error {
  let value = without_credentials(value);
  anyhow::anyhow!(
    "The server address \"{value}\" is not valid. Enter an HTTP or HTTPS domain, or an IP address with an optional port. For example: https://dopbase.example.com or 192.168.1.20:8840"
  )
}

fn invalid_server_port() -> anyhow::Error {
  anyhow::anyhow!("The server port must be between 1 and 65535. For example: 192.168.1.20:8840")
}
fn version() -> u32 {
  CLIENT_CONFIG_VERSION
}

fn legacy_version() -> u32 {
  LEGACY_CLIENT_CONFIG_VERSION
}
