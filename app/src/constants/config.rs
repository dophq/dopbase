/// Default network port. Change here and `DEFAULT_BIND_ADDRESS` /
/// `DEFAULT_PUBLIC_URL` must stay in sync (guarded by a test below).
pub const DEFAULT_PORT: u16 = 8840;
pub const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8840";
pub const DEFAULT_PUBLIC_URL: &str = "http://localhost:8840";
pub const SERVER_HOST_PLACEHOLDER: &str = "SERVER_HOST";
pub const DATA_DIRECTORY_NAME: &str = ".dopbase";
pub const DATABASE_FILENAME: &str = "dopbase.db";
pub const CLIENT_CONFIG_FILENAME: &str = "dopbase.toml";
/// The client file's old name. The CLI and the server move it to
/// `CLIENT_CONFIG_FILENAME` the first time they find it.
pub const LEGACY_CLIENT_CONFIG_FILENAME: &str = "config.toml";
pub const MASTER_KEY_FILENAME: &str = "master.key";
pub const SERVER_CONFIG_FILENAME: &str = "server.toml";
/// The PID file a background server wrote in Dopbase 0.2.1 and earlier.
/// Only read, to name a server of that kind that is still running.
pub const LEGACY_PID_FILENAME: &str = "dopbase.pid";

/// Subdirectory of the data directory where retention archives expired audit
/// records before deleting them.
pub const AUDIT_ARCHIVE_DIRECTORY_NAME: &str = "audit-archive";

/// How often a running server applies audit retention. Records can outlive
/// `audit_retention_days` by up to this long.
pub const AUDIT_RETENTION_INTERVAL: std::time::Duration =
  std::time::Duration::from_secs(24 * 60 * 60);

/// Days audit records are kept when nothing sets `audit_retention_days`.
pub const DEFAULT_AUDIT_RETENTION_DAYS: u64 = 365;

pub const ENV_AUDIT_RETENTION_DAYS: &str = "DOPBASE_AUDIT_RETENTION_DAYS";
pub const ENV_SECRET_HISTORY_VERSIONS: &str = "DOPBASE_SECRET_HISTORY_VERSIONS";
pub const ENV_REAUTH_INTERVAL_MINUTES: &str = "DOPBASE_REAUTH_INTERVAL_MINUTES";

/// Re-authentication is an opt-in layer: 0 turns the check off until the
/// operator sets an interval.
pub const DEFAULT_REAUTH_INTERVAL_MINUTES: u32 = 0;
/// Matches the 24-hour absolute browser session lifetime.
pub const MAX_REAUTH_INTERVAL_MINUTES: u32 = 1440;

/// Versions per secret that keep their encrypted value. Older versions keep
/// their metadata only.
pub const DEFAULT_SECRET_HISTORY_VERSIONS: u32 = 20;
/// Two is the smallest count that still leaves a version to roll back to.
pub const MIN_SECRET_HISTORY_VERSIONS: u32 = 2;
pub const MAX_SECRET_HISTORY_VERSIONS: u32 = 1000;
pub const ENV_TRUSTED_PROXIES: &str = "DOPBASE_TRUSTED_PROXIES";
pub const ENV_DATA_DIR: &str = "DOPBASE_DATA_DIR";
pub const ENV_DOCS: &str = "DOPBASE_DOCS";
pub const ENV_WEB_UI: &str = "DOPBASE_WEB_UI";
pub const ENV_UPDATE_CHECK: &str = "DOPBASE_UPDATE_CHECK";
pub const ENV_ERROR_REPORTING: &str = "DOPBASE_ERROR_REPORTING";
pub const ENV_VERSION_WARNING: &str = "DOPBASE_VERSION_WARNING";
pub const ENV_SSO: &str = "DOPBASE_SSO";
pub const ENV_RBAC: &str = "DOPBASE_RBAC";
pub const ENV_RBAC_ROLES: &str = "DOPBASE_RBAC_ROLES";
pub const ENV_RBAC_MAX_USERS: &str = "DOPBASE_RBAC_MAX_USERS";
pub const ENV_SECRET_REFERENCES: &str = "DOPBASE_SECRET_REFERENCES";
pub const ENV_SECRET_EDITOR: &str = "DOPBASE_SECRET_EDITOR";
pub const ENV_HOST: &str = "DOPBASE_HOST";
pub const ENV_MASTER_KEY_PATH: &str = "DOPBASE_MASTER_KEY_PATH";
pub const ENV_PORT: &str = "DOPBASE_PORT";
pub const ENV_PUBLIC_URL: &str = "DOPBASE_PUBLIC_URL";
pub const ENV_ROOT_EMAIL: &str = "DOPBASE_ROOT_EMAIL";
pub const ENV_RUN_ENVIRONMENT: &str = "DOPBASE_ENV";
pub const ENV_SERVER: &str = "DOPBASE_SERVER";
/// The old name of `ENV_SERVER`. It is refused, never read, so a shell that
/// still sets it fails loudly instead of quietly using another server.
pub const ENV_LEGACY_SERVER_URL: &str = "DOPBASE_URL";
pub const ENV_SHUTDOWN_GRACE_SECONDS: &str = "DOPBASE_SHUTDOWN_GRACE_SECONDS";
pub const ENV_TOKEN: &str = "DOPBASE_TOKEN";
/// Not read yet; reserved so a future file-mount mode cannot be spoofed by a
/// stored secret.
pub const ENV_SECRETS_PATH: &str = "DOPBASE_SECRETS_PATH";

/// Control variables `dopbase run` never injects from stored secrets.
pub const RUN_RESERVED_NAMES: [&str; 6] = [
  ENV_TOKEN,
  ENV_SERVER,
  ENV_LEGACY_SERVER_URL,
  ENV_RUN_ENVIRONMENT,
  ENV_DATA_DIR,
  ENV_SECRETS_PATH,
];
/// Shell variables `dopbase run` never injects from stored secrets: the
/// union of what Doppler and Infisical skip.
pub const RUN_SHELL_RESERVED_NAMES: [&str; 4] = ["PATH", "HOME", "PS1", "PS2"];
pub const RUN_SHELL_RESERVED_PREFIXES: [&str; 2] = ["XDG_", "LC_"];
/// Names that make a program load extra code or run extra commands.
/// `dopbase run` skips them unless `--only` names them, then warns. Some
/// run a command with no file on disk (`GIT_SSH_COMMAND`, `PAGER`), so a
/// person who can write secrets could otherwise run commands wherever the
/// environment is used.
pub const RUN_CODE_LOADING_NAMES: [&str; 32] = [
  // Dynamic loaders.
  "LD_PRELOAD",
  "LD_LIBRARY_PATH",
  "LD_AUDIT",
  "DYLD_INSERT_LIBRARIES",
  "DYLD_LIBRARY_PATH",
  "DYLD_FRAMEWORK_PATH",
  // Language runtimes.
  "NODE_OPTIONS",
  "NODE_PATH",
  "PERL5OPT",
  "PERL5LIB",
  "PYTHONWARNINGS",
  "PYTHONPATH",
  "RUBYOPT",
  "RUBYLIB",
  "JAVA_TOOL_OPTIONS",
  "JDK_JAVA_OPTIONS",
  "_JAVA_OPTIONS",
  "PHPRC",
  // Shells.
  "BASH_ENV",
  "PROMPT_COMMAND",
  // `zsh -c` reads `$ZDOTDIR/.zshenv` before the command.
  "ZDOTDIR",
  // Git, SSH and the tools they start.
  "GIT_SSH",
  "GIT_SSH_COMMAND",
  "GIT_PROXY_COMMAND",
  "GIT_EXTERNAL_DIFF",
  "GIT_ASKPASS",
  "SSH_ASKPASS",
  "GIT_PAGER",
  "GIT_EDITOR",
  "PAGER",
  "EDITOR",
  "VISUAL",
];
/// Prefixes treated like [`RUN_CODE_LOADING_NAMES`]. `GIT_CONFIG_COUNT`
/// with `GIT_CONFIG_KEY_n` and `GIT_CONFIG_VALUE_n` sets any Git option,
/// `core.fsmonitor` and `core.sshCommand` included.
pub const RUN_CODE_LOADING_PREFIXES: [&str; 1] = ["GIT_CONFIG_"];
/// Names that change program behavior without loading code. `dopbase run`
/// injects them and warns.
pub const RUN_SENSITIVE_NAMES: [&str; 5] = [
  "NODE_VERSION",
  "BROWSER",
  "HOSTNAME",
  "WINDIR",
  "USERPROFILE",
];

/// Every environment variable read by the Dopbase executable.
pub const fn executable_environment_names() -> [&'static str; 26] {
  [
    ENV_TOKEN,
    ENV_SERVER,
    ENV_LEGACY_SERVER_URL,
    ENV_RUN_ENVIRONMENT,
    ENV_ROOT_EMAIL,
    ENV_DATA_DIR,
    ENV_HOST,
    ENV_PORT,
    ENV_PUBLIC_URL,
    ENV_DOCS,
    ENV_WEB_UI,
    ENV_UPDATE_CHECK,
    ENV_ERROR_REPORTING,
    ENV_VERSION_WARNING,
    ENV_MASTER_KEY_PATH,
    ENV_SHUTDOWN_GRACE_SECONDS,
    ENV_AUDIT_RETENTION_DAYS,
    ENV_SECRET_HISTORY_VERSIONS,
    ENV_REAUTH_INTERVAL_MINUTES,
    ENV_TRUSTED_PROXIES,
    ENV_SSO,
    ENV_RBAC,
    ENV_RBAC_ROLES,
    ENV_RBAC_MAX_USERS,
    ENV_SECRET_REFERENCES,
    ENV_SECRET_EDITOR,
  ]
}
