use std::collections::BTreeMap;

use crate::{models::SecretInput, services::authx::Level};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// How a file secret's value holds the file: the text as it is, or base64
/// for a file that isn't text.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileEncoding {
  Text,
  Base64,
}
impl FileEncoding {
  /// The value stored in `secret_versions.file_encoding`.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Text => "text",
      Self::Base64 => "base64",
    }
  }
  pub fn parse(value: &str) -> Option<Self> {
    match value {
      "text" => Some(Self::Text),
      "base64" => Some(Self::Base64),
      _ => None,
    }
  }
}
/// Set when a version was stored from a file. The value is still text;
/// this says which file it came from.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct SecretFile {
  /// The file's own name, without a path.
  pub name: String,
  pub encoding: FileEncoding,
  /// The file's size in bytes, before any base64.
  pub size: i64,
}
/// The file tag a client sends with a value. The server works out the size.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct SecretFileInput {
  pub name: String,
  pub encoding: FileEncoding,
}
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretMetadata {
  pub key: String,
  pub version: i64,
  pub created_at: String,
  pub updated_at: String,
  /// Present when the current version was stored from a file.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub file: Option<SecretFile>,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetSecretRequest {
  /// The value to store. Send it or `generate`, not both.
  #[serde(default)]
  pub value: Option<String>,
  /// Have the server make a random value instead of sending one. The
  /// response never includes it; reveal the secret to read it.
  #[serde(default)]
  pub generate: Option<GenerateSpec>,
  /// Only create the key. If it exists by the time the write runs, the
  /// request is refused with `SECRET_VERSION_CONFLICT` and nothing changes,
  /// so a value someone else just set isn't overwritten. Defaults to
  /// `false`.
  #[serde(default)]
  pub create_only: bool,
  /// Marks the value as a file. With `base64` the value must be the
  /// file's bytes in standard base64. Leave it out for a plain value,
  /// which also removes the tag from a secret that had one.
  #[serde(default)]
  pub file: Option<SecretFileInput>,
}
/// What a generated value looks like. An unknown field is refused, so a
/// misspelt `bytes` can't quietly fall back to the default size.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerateSpec {
  pub format: GenerateFormat,
  /// Bytes of entropy, 16 to 1024. Defaults to 32.
  #[serde(default = "default_generate_bytes")]
  pub bytes: u32,
}
fn default_generate_bytes() -> u32 {
  crate::utils::generator::DEFAULT_GENERATE_BYTES
}
pub use crate::utils::generator::GenerateFormat;
#[derive(Serialize, ToSchema)]
pub struct RevealedSecret {
  pub key: String,
  pub value: String,
  pub version: i64,
  /// Present when this version was stored from a file.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub file: Option<SecretFile>,
  /// With `references=resolve`, each reference still in `value` and why
  /// nothing filled it in. Left out when there are none.
  #[serde(skip_serializing_if = "Vec::is_empty")]
  pub unfilled: Vec<UnfilledReference>,
}
/// A reference left as written in a filled-in value.
#[derive(Clone, Debug, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UnfilledReference {
  /// The reference as written, from `$` to `}`.
  pub reference: String,
  #[serde(flatten)]
  pub reason: UnfilledReason,
}
/// Why a reference was left as written.
#[derive(Clone, Debug, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum UnfilledReason {
  /// No secret has that name.
  Missing,
  /// The name is a file secret, and references can't name files.
  File,
  /// The named secret is in a loop of secrets that refer to each other, or
  /// names itself, so no final value exists.
  Loop {
    /// Every secret in the loop, sorted.
    keys: Vec<String>,
  },
  /// The named secret would pass 64 KiB filled in.
  TooLarge,
  /// This value would pass 64 KiB filled in, so all of it stays as written.
  ValueTooLarge,
  /// The environment would pass its size limit filled in, so every value
  /// stays as written.
  EnvironmentTooLarge,
}
#[derive(Clone, Copy, Debug, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ImportMode {
  Merge,
  Replace,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportSecretsRequest {
  pub mode: ImportMode,
  #[serde(default)]
  pub dry_run: bool,
  pub entries: Vec<SecretInput>,
  /// `.env` editor layout (comments, ordering, empty `KEY=` slots with no
  /// values). When present, it is persisted alongside the import so the
  /// editor view survives reloads.
  #[serde(default)]
  pub env_layout: Option<String>,
  /// Collection revision returned by export or a dry run. Preview and apply
  /// fail if the environment has changed since that snapshot.
  #[serde(default)]
  pub expected_revision: Option<String>,
  /// Leave file secrets alone: a replace import keeps the ones its entries
  /// don't name, and an entry that names one is refused with
  /// `SECRET_IS_FILE`. The `.env` editors send it, because they never load
  /// file secrets.
  #[serde(default)]
  pub keep_files: bool,
  /// File tags for entries of this import, by key. A tag is stored when
  /// its entry is added or updated.
  #[serde(default)]
  pub files: BTreeMap<String, SecretFileInput>,
}
/// The stored `.env` editor layout for one environment. Contains no secret
/// values — comments, blank lines, ordering, and empty `KEY=` slots only.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnvLayoutResponse {
  pub layout: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportSecretsResponse {
  pub added_keys: Vec<String>,
  pub updated_keys: Vec<String>,
  pub unchanged_keys: Vec<String>,
  pub deleted_keys: Vec<String>,
  /// Updated or deleted keys that hold a file before this import.
  pub file_keys: Vec<String>,
  pub dry_run: bool,
  pub revision: String,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportSecretsResponse {
  pub entries: Vec<SecretInput>,
  /// Revision of the same snapshot as the exported values and layout.
  pub revision: String,
  /// Comments and empty key slots. Contains no values.
  pub env_layout: Option<String>,
  /// Which entries are files, by key.
  pub files: BTreeMap<String, SecretFile>,
}
/// Which secrets an export leaves out.
#[derive(Clone, Copy, Debug, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportFiles {
  /// Leave file secrets out of the entries and the layout.
  Exclude,
}
/// Which form exported values take.
#[derive(Clone, Copy, Debug, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportReferences {
  /// Fill in `${KEY}` references, as an app receives the values. Has no
  /// effect while secret references are off on the server.
  Resolve,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct ExportQuery {
  /// `exclude` leaves file secrets out, for editing the rest as `.env`
  /// text.
  pub files: Option<ExportFiles>,
  /// `resolve` fills in `${KEY}` references. Without it values come back
  /// as stored.
  pub references: Option<ExportReferences>,
  /// Comma-separated keys to export, such as `API_KEY,DB_URL`. Only these
  /// are sent and recorded in the audit log, and the layout is left out. A
  /// key that isn't stored is simply absent. With `references=resolve`, the
  /// keys left out still fill in references.
  pub keys: Option<String>,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct RevealQuery {
  /// `resolve` fills in the value's `${KEY}` references, as an app gets
  /// it. Without it the value comes back as stored.
  pub references: Option<ExportReferences>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSecretsResponse {
  pub project: String,
  pub environment: String,
  pub environment_id: String,
  pub entries: Vec<SecretInput>,
  /// Which entries are files, by key.
  pub files: BTreeMap<String, SecretFile>,
}

/// One stored version of a secret. Never contains the value.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretVersion {
  pub version: i64,
  /// `created`, `updated`, `imported`, `rolled_back`, or `legacy` for a
  /// value stored before version history existed.
  pub change_type: String,
  /// The version whose value a rollback restored.
  pub source_version: Option<i64>,
  pub actor_type: String,
  pub actor_label: Option<String>,
  pub created_at: String,
  /// True for the version the secret currently holds.
  pub current: bool,
  /// False once retention removed the encrypted value. The metadata stays.
  pub restorable: bool,
  /// Present when this version was stored from a file.
  #[serde(skip_serializing_if = "Option::is_none")]
  pub file: Option<SecretFile>,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
#[serde(rename_all = "camelCase")]
pub struct SecretVersionQuery {
  /// Page size, 1 to 200. Defaults to 50.
  pub limit: Option<u32>,
  /// Return only versions older than this one.
  pub before: Option<i64>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretVersionPage {
  /// Newest first.
  pub items: Vec<SecretVersion>,
  /// Pass as `before` to fetch the next page. Absent on the last page.
  pub next_before: Option<i64>,
  /// How many of the newest versions keep their value.
  pub retained_versions: u32,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RollbackSecretRequest {
  /// The version whose value becomes current again.
  pub version: i64,
  /// The current version the caller saw. When it no longer matches, the
  /// rollback is refused with `SECRET_VERSION_CONFLICT`.
  #[serde(default)]
  pub expected_version: Option<i64>,
}
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct CompareQuery {
  /// Comma-separated ids of up to three environments in the base's
  /// project. Each is read against the base.
  pub with: Option<String>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompareEnvironment {
  pub id: String,
  pub name: String,
  pub protected: bool,
  /// What the caller can do in this environment.
  pub level: Level,
  /// False when the caller lacks Read here or on the base, so only which
  /// keys exist is known.
  pub values_compared: bool,
}
/// One environment's state for one key.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompareCell {
  /// The current version, or absent when the key isn't set there.
  pub version: Option<i64>,
  /// Whether the value matches the base. Absent when either side is
  /// missing or values weren't compared.
  pub same_as_base: Option<bool>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompareKey {
  pub key: String,
  /// The base's current version, or absent when the base lacks the key.
  pub base: Option<i64>,
  /// One cell per compared environment, in request order.
  pub others: Vec<CompareCell>,
}
/// Every key in the base or any compared environment. Never contains
/// values or anything derived from them beyond `sameAsBase`.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompareResponse {
  pub base: CompareEnvironment,
  pub environments: Vec<CompareEnvironment>,
  pub keys: Vec<CompareKey>,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CopySecretRequest {
  /// The environment to copy the value from, in the same project.
  pub from: String,
  /// The target's current version the caller saw, or absent when the
  /// target didn't have the key. A mismatch is refused with
  /// `SECRET_VERSION_CONFLICT`.
  #[serde(default)]
  pub expected_version: Option<i64>,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CopySecretsRequest {
  /// The environment to copy from, in the same project.
  pub from: String,
  /// Keys to copy. Each must exist in the source.
  pub keys: Vec<String>,
  /// Copy the source's values too. Without it every key is created with an
  /// empty value, and Names only on the source is enough.
  #[serde(default)]
  pub values: bool,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CopySecretsResponse {
  /// Keys created here, A to Z.
  pub copied_keys: Vec<String>,
  /// Keys left alone because this environment already has them.
  pub skipped_keys: Vec<String>,
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RollbackSecretResponse {
  pub key: String,
  /// The new current version.
  pub version: i64,
  /// The version whose value was restored.
  pub source_version: i64,
  /// The version that was current before the rollback.
  pub previous_version: i64,
  pub created_at: String,
  pub updated_at: String,
}
