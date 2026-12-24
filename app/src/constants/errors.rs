pub const AUTHENTICATION_INVALID: &str = "AUTHENTICATION_INVALID";
pub const AUTHORIZATION_DENIED: &str = "AUTHORIZATION_DENIED";
/// A failure the CLI found itself. A server's own codes are printed as sent.
pub const CLI_ERROR: &str = "CLI_ERROR";
/// The person stopped a prompt.
pub const CLI_CANCELLED: &str = "CLI_CANCELLED";
/// The arguments could not be read. Exits with 2, unlike [`CLI_ERROR`].
pub const CLI_USAGE: &str = "CLI_USAGE";
pub const CLI_UPGRADE_REQUIRED: &str = "CLI_UPGRADE_REQUIRED";
pub const DEVICE_ACCESS_DENIED: &str = "DEVICE_ACCESS_DENIED";
pub const DEVICE_CODE_EXPIRED: &str = "DEVICE_CODE_EXPIRED";
pub const ENVIRONMENT_NOT_FOUND: &str = "ENVIRONMENT_NOT_FOUND";
pub const DEVICE_CODE_INVALID: &str = "DEVICE_CODE_INVALID";
pub const EMAIL_INVALID: &str = "EMAIL_INVALID";
pub const SSO_CLIENT_INVALID: &str = "SSO_CLIENT_INVALID";
pub const SSO_DISCOVERY_FAILED: &str = "SSO_DISCOVERY_FAILED";
pub const SSO_ISSUER_INVALID: &str = "SSO_ISSUER_INVALID";
pub const SSO_NAME_INVALID: &str = "SSO_NAME_INVALID";
pub const SSO_PRESET_INVALID: &str = "SSO_PRESET_INVALID";
pub const SSO_HANDOFF_INVALID: &str = "SSO_HANDOFF_INVALID";
pub const SSO_NOT_CONFIGURED: &str = "SSO_NOT_CONFIGURED";
pub const SSO_NOT_LINKED: &str = "SSO_NOT_LINKED";
pub const SSO_NOT_VERIFIED: &str = "SSO_NOT_VERIFIED";
pub const SSO_PUBLIC_URL_INSECURE: &str = "SSO_PUBLIC_URL_INSECURE";
pub const FEATURE_DISABLED: &str = "FEATURE_DISABLED";
pub const USER_LIMIT_REACHED: &str = "USER_LIMIT_REACHED";
pub const ENVIRONMENT_NAME_INVALID: &str = "ENVIRONMENT_NAME_INVALID";
pub const IMPORT_DUPLICATE_KEY: &str = "IMPORT_DUPLICATE_KEY";
pub const INTERNAL_ERROR: &str = "INTERNAL_ERROR";
pub const PASSCODE_INVALID: &str = "PASSCODE_INVALID";
pub const PASSWORD_LOGIN_DISABLED: &str = "PASSWORD_LOGIN_DISABLED";
pub const PASSWORD_NOT_SET: &str = "PASSWORD_NOT_SET";
pub const PASSWORD_REQUIRED: &str = "PASSWORD_REQUIRED";
pub const PROJECT_NOT_FOUND: &str = "PROJECT_NOT_FOUND";
pub const RATE_LIMITED: &str = "RATE_LIMITED";
pub const REQUEST_INVALID: &str = "REQUEST_INVALID";
pub const RUNNER_TOKEN_REQUIRED: &str = "RUNNER_TOKEN_REQUIRED";
pub const SECRET_FILE_INVALID: &str = "SECRET_FILE_INVALID";
pub const SECRET_GENERATE_INVALID: &str = "SECRET_GENERATE_INVALID";
pub const EXPORT_KEYS_INVALID: &str = "EXPORT_KEYS_INVALID";
pub const SECRET_IS_FILE: &str = "SECRET_IS_FILE";
pub const SECRET_LIMIT_EXCEEDED: &str = "SECRET_LIMIT_EXCEEDED";
pub const TOKEN_SCOPE_INVALID: &str = "TOKEN_SCOPE_INVALID";

pub const CSRF_REQUIRED_MESSAGE: &str = "A valid CSRF token is required.";
pub const EMAIL_INVALID_MESSAGE: &str = "Please use proper email";
pub const SECRET_COUNT_LIMIT_MESSAGE: &str = "An environment may contain at most 1,000 secrets.";
pub const SECRET_TOTAL_SIZE_LIMIT_MESSAGE: &str = "Secret values may total at most 2 MiB.";
