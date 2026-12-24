use std::time::Duration;

/// How long the server spends on a request, and the CLI waits for one.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The same for a backup sent or fetched whole, and for a restore, which
/// copies the whole instance. The server gives its long routes this, and the
/// CLI gives its transfers the same, so neither side gives up first.
pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How long the CLI waits to connect. Short even for a transfer, so a server
/// that isn't there fails fast.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long `dopbase run` waits for its secrets, retry included. A busy
/// server can wait 5 seconds for a database connection and 5 more for the
/// write lock before it answers.
pub const RUNTIME_FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// The pause before `dopbase run` tries a failed fetch again.
pub const RUNTIME_RETRY_PAUSE: Duration = Duration::from_millis(500);

pub const BROWSER_SESSION_ABSOLUTE_HOURS: i64 = 24;
pub const BROWSER_SESSION_IDLE_HOURS: i64 = 8;
pub const CLI_SESSION_ABSOLUTE_DAYS: i64 = 90;
pub const CLI_SESSION_IDLE_DAYS: i64 = 30;
/// A revoked or expired token stays in its token list this long, then only
/// the audit log shows it. Lists stay short however many tokens rotate.
pub const DEAD_TOKEN_LIST_DAYS: i64 = 30;
/// A runner token's `last_used_at` is written at most this often, so a
/// polling runner doesn't write on every request.
pub const RUNNER_LAST_USED_SECONDS: i64 = 60;
/// How long a browser CLI login stays open for approval.
pub const CLI_DEVICE_CODE_MINUTES: i64 = 10;
/// The slowest the CLI may poll; faster polls get `slowDown`.
pub const CLI_DEVICE_POLL_INTERVAL_SECONDS: i64 = 5;
/// Cap on unexpired pending requests, so the anonymous endpoint cannot
/// grow the table without bound.
pub const MAX_PENDING_CLI_DEVICE_REQUESTS: usize = 1_000;
/// Per client, so one client cannot use up the global cap. An IPv6 client
/// is its /64. Behind a proxy that is not in `trusted_proxies`, every
/// client shares one.
pub const MAX_PENDING_CLI_DEVICE_REQUESTS_PER_CLIENT: usize = 20;
/// How long a sign-in may stay at the identity provider.
pub const SSO_FLOW_MINUTES: i64 = 10;
/// How long the Admin UI has to exchange a finished sign-in for a session.
pub const SSO_HANDOFF_SECONDS: i64 = 60;
pub const MAX_PENDING_SSO_FLOWS: usize = 1_000;
pub const MAX_PENDING_SSO_FLOWS_PER_CLIENT: usize = 20;
/// Lifetime of a `dopbase admin passcode` launch passcode when `--ttl` is
/// not given, and the range `--ttl` accepts.
pub const LAUNCH_PASSCODE_DEFAULT_SECONDS: i64 = 60;
pub const LAUNCH_PASSCODE_MIN_SECONDS: i64 = 15;
pub const LAUNCH_PASSCODE_MAX_SECONDS: i64 = 600;
/// Wrong tries that burn a launch passcode.
pub const LAUNCH_PASSCODE_MAX_FAILURES: i64 = 5;

pub const MAX_SECRETS_PER_ENVIRONMENT: usize = 1_000;
/// How many environments one comparison reads against its base.
pub const MAX_COMPARE_ENVIRONMENTS: usize = 3;
pub const MAX_SECRET_COLLECTION_BYTES: usize = 2 * 1024 * 1024;
/// Upper bound for a stored `.env` editor layout (comments, ordering, and
/// empty `KEY=` slots — never secret values).
pub const MAX_ENV_LAYOUT_BYTES: usize = 64 * 1024;
/// Lifetime of a runner token created without `expiresIn`, and the longest
/// one it may ask for. Runner tokens always expire.
/// The setup-restore form's small fields. They're read before the setup
/// token is checked (the token) or right after it (the master key), so they
/// stay small: a setup token is under 100 bytes, and a master key file is
/// 32 raw bytes or 64 hex characters.
pub const MAX_SETUP_TOKEN_FIELD_BYTES: usize = 256;
pub const MAX_MASTER_KEY_FIELD_BYTES: usize = 1024;
pub const RUNNER_TOKEN_DEFAULT_DAYS: i64 = 90;
pub const RUNNER_TOKEN_MAX_DAYS: i64 = 365;
