use app::{
  cli::{
    commands::cache::{
      CacheAge,
      store::{self, CachedRuntime},
    },
    local_config::{ClientConfig, ResolvedServer, ServerSource},
  },
  models::SecretInput,
};
use chrono::{Duration, TimeZone, Utc};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, process::Command, str::FromStr};
use tempfile::TempDir;

const SERVER_URL: &str = "https://cache.example.com";
const TOKEN: &str = "dbt_cache_credential_marker";
/// The commands below pass `DOPBASE_TOKEN`, so their cache is this one.
const SLOT: &str = "environment";
const SECRET_KEY: &str = "PRIVATE_CACHE_KEY_MARKER";
const SECRET_VALUE: &str = "private-cache-value-marker";

fn server(directory: &TempDir) -> ResolvedServer {
  ResolvedServer {
    url: SERVER_URL.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  }
}

fn cache_paths(server: &ResolvedServer) -> (PathBuf, PathBuf, PathBuf) {
  let root = server.config_path.parent().unwrap();
  let directory = root.join("run-cache");
  let name = format!(
    "{:x}",
    Sha256::digest(format!("{}\0{SLOT}", server.url).as_bytes())
  );
  (
    root.join("run-cache-key"),
    directory.join(&name),
    directory.join(format!("{name}.lock")),
  )
}

fn cached_runtime(
  environment: &str,
  id: &str,
  fetched_at: chrono::DateTime<Utc>,
) -> CachedRuntime {
  CachedRuntime {
    project: "billing".into(),
    environment: environment.into(),
    environment_id: id.into(),
    aliases: vec![format!("alias-{environment}")],
    fetched_at,
    entries: vec![SecretInput {
      key: SECRET_KEY.into(),
      value: SECRET_VALUE.into(),
    }],
    files: Default::default(),
  }
}

fn save(
  server: &ResolvedServer,
  runtime: &CachedRuntime,
) {
  store::save(
    server,
    TOKEN,
    SLOT,
    &format!("billing/{}", runtime.environment),
    runtime,
  )
  .unwrap();
}

fn command(directory: &TempDir) -> Command {
  let mut command = Command::new(env!("CARGO_BIN_EXE_dopbase"));
  command
    .env("DOPBASE_TOKEN", TOKEN)
    .args(["--data-dir", directory.path().to_str().unwrap()])
    .args(["--server", SERVER_URL]);
  command
}

#[test]
fn cache_age_accepts_supported_units_and_rejects_invalid_values() {
  for (value, seconds) in [("9s", 9), ("3m", 180), ("2h", 7200), ("14d", 1_209_600)] {
    assert_eq!(CacheAge::from_str(value).unwrap().seconds(), seconds);
  }
  for value in ["", "14", "0d", "-1d", "1w", "1.5d", "一天"] {
    assert!(CacheAge::from_str(value).is_err(), "{value}");
  }
}

#[test]
fn missing_cache_lists_as_empty_without_requiring_authentication() {
  let directory = TempDir::new().unwrap();
  let output = command(&directory)
    .env("DOPBASE_TOKEN", "")
    .args(["--json", "cache", "list"])
    .output()
    .unwrap();
  assert!(output.status.success(), "{output:?}");
  let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(value["entry_count"], 0);
  assert!(!directory.path().join("run-cache").exists());
}

#[test]
fn inspection_lists_metadata_without_exposing_cached_secrets() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let now = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
  save(
    &server,
    &cached_runtime("production", "env_prod", now - Duration::days(20)),
  );
  save(
    &server,
    &cached_runtime("staging", "env_stage", now - Duration::hours(3)),
  );
  save(
    &server,
    &cached_runtime("review", "env_review", now - Duration::minutes(5)),
  );

  let snapshot = store::inspect(&server, Some(TOKEN), SLOT, now).unwrap();
  assert_eq!(snapshot.server, SERVER_URL);
  assert_eq!(snapshot.entries.len(), 3);
  assert_eq!(snapshot.entries[0].environment, "production");
  assert_eq!(snapshot.entries[0].age, "20d");
  assert!(snapshot.entries[0].aliases.contains(&"env_prod".into()));
  assert_eq!(snapshot.entries[1].environment, "review");
  assert_eq!(snapshot.entries[1].age, "5m");

  let output = command(&directory)
    .args(["--json", "cache", "list"])
    .output()
    .unwrap();
  assert!(output.status.success(), "{output:?}");
  let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
  assert_eq!(value["server"], SERVER_URL);
  assert_eq!(value["entry_count"], 3);
  let rendered = String::from_utf8(output.stdout).unwrap();
  for private in [TOKEN, SECRET_KEY, SECRET_VALUE, "ciphertext", "nonce"] {
    assert!(!rendered.contains(private), "output exposed {private}");
  }
}

#[test]
fn age_cleanup_is_strict_at_the_boundary_and_preserves_concurrent_refreshes() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let now = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
  save(
    &server,
    &cached_runtime(
      "old",
      "env_old",
      now - Duration::days(14) - Duration::seconds(1),
    ),
  );
  save(
    &server,
    &cached_runtime("boundary", "env_boundary", now - Duration::days(14)),
  );
  save(
    &server,
    &cached_runtime("fresh", "env_fresh", now - Duration::days(1)),
  );

  let snapshot = store::inspect(&server, Some(TOKEN), SLOT, now).unwrap();
  let candidates = snapshot
    .entries
    .iter()
    .filter(|entry| entry.is_older_than(now, 14 * 24 * 60 * 60))
    .map(|entry| entry.candidate())
    .collect::<Vec<_>>();
  assert_eq!(candidates.len(), 1);

  save(
    &server,
    &cached_runtime("old", "env_old", now + Duration::seconds(1)),
  );
  let removal = store::remove(&server, TOKEN, SLOT, &candidates, now).unwrap();
  assert!(removal.removed.is_empty());
  assert_eq!(removal.remaining_count, 3);
}

#[test]
fn dry_run_makes_no_changes_and_default_cleanup_removes_only_old_entries() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let now = Utc::now();
  save(
    &server,
    &cached_runtime("old", "env_old", now - Duration::days(20)),
  );
  save(
    &server,
    &cached_runtime("fresh", "env_fresh", now - Duration::days(1)),
  );
  let (_, cache_path, lock_path) = cache_paths(&server);
  let before_cache = fs::read(&cache_path).unwrap();
  let before_lock = fs::read(&lock_path).unwrap();

  let dry = command(&directory)
    .args(["--json", "cache", "clean", "--dry-run"])
    .output()
    .unwrap();
  assert!(dry.status.success(), "{dry:?}");
  let value: serde_json::Value = serde_json::from_slice(&dry.stdout).unwrap();
  assert_eq!(value["dry_run"], true);
  assert_eq!(value["older_than"], "14d");
  assert_eq!(value["matched_count"], 1);
  assert_eq!(value["removed_count"], 0);
  assert_eq!(fs::read(&cache_path).unwrap(), before_cache);
  assert_eq!(fs::read(&lock_path).unwrap(), before_lock);

  let clean = command(&directory)
    .args(["--json", "cache", "clean", "--yes"])
    .output()
    .unwrap();
  assert!(clean.status.success(), "{clean:?}");
  let value: serde_json::Value = serde_json::from_slice(&clean.stdout).unwrap();
  assert_eq!(value["removed_count"], 1);
  assert_eq!(value["remaining_count"], 1);
  let snapshot = store::inspect(&server, Some(TOKEN), SLOT, Utc::now()).unwrap();
  assert_eq!(snapshot.entries.len(), 1);
  assert_eq!(snapshot.entries[0].environment_id, "env_fresh");
  assert_eq!(
    fs::read_dir(cache_path.parent().unwrap())
      .unwrap()
      .filter_map(Result::ok)
      .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp"))
      .count(),
    0
  );
}

#[test]
fn destructive_cleanup_requires_confirmation_and_all_removes_the_cache_document() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(&server, &cached_runtime("fresh", "env_fresh", Utc::now()));
  let (key_path, cache_path, lock_path) = cache_paths(&server);

  let refused = command(&directory)
    .args(["cache", "clean", "--all"])
    .output()
    .unwrap();
  assert!(!refused.status.success());
  assert!(String::from_utf8_lossy(&refused.stderr).contains("Pass --yes"));
  assert!(cache_path.exists());

  let removed = command(&directory)
    .args(["--json", "cache", "clean", "--all", "--yes"])
    .output()
    .unwrap();
  assert!(removed.status.success(), "{removed:?}");
  let value: serde_json::Value = serde_json::from_slice(&removed.stdout).unwrap();
  assert_eq!(value["all"], true);
  assert!(value["older_than"].is_null());
  assert_eq!(value["removed_count"], 1);
  assert!(!cache_path.exists());
  assert!(key_path.exists());
  assert!(lock_path.exists());

  let empty = command(&directory)
    .args(["--json", "cache", "list"])
    .output()
    .unwrap();
  assert!(empty.status.success(), "{empty:?}");
  let value: serde_json::Value = serde_json::from_slice(&empty.stdout).unwrap();
  assert_eq!(value["entry_count"], 0);
}

#[test]
fn corrupt_cache_is_reported_with_recovery_steps_and_never_changed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(
    &server,
    &cached_runtime("production", "env_prod", Utc::now() - Duration::days(30)),
  );
  let (_, cache_path, _) = cache_paths(&server);
  let mut damaged = fs::read(&cache_path).unwrap();
  let last = damaged.len() - 1;
  damaged[last] ^= 1;
  fs::write(&cache_path, &damaged).unwrap();

  let output = command(&directory)
    .args(["cache", "clean", "--all", "--yes"])
    .output()
    .unwrap();
  assert!(!output.status.success());
  let error = String::from_utf8_lossy(&output.stderr);
  assert!(error.contains(cache_path.to_str().unwrap()), "{error}");
  assert!(error.contains("The file was not changed"), "{error}");
  assert!(
    error.contains("move it out of the run-cache directory"),
    "{error}"
  );
  assert_eq!(fs::read(cache_path).unwrap(), damaged);
}

fn last_line(output: &std::process::Output) -> String {
  String::from_utf8_lossy(&output.stdout)
    .lines()
    .last()
    .unwrap_or_default()
    .to_owned()
}

#[test]
fn cache_list_shows_a_row_per_environment_and_counts_them() {
  use super::support::row;
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(
    &server,
    &cached_runtime("production", "env_prod", Utc::now() - Duration::days(20)),
  );
  let single = command(&directory)
    .args(["cache", "list"])
    .output()
    .unwrap();
  assert!(single.status.success(), "{single:?}");
  assert_eq!(last_line(&single), "1 cached environment");

  save(&server, &cached_runtime("staging", "env_stage", Utc::now()));
  let listed = command(&directory)
    .args(["cache", "list"])
    .output()
    .unwrap();
  assert!(listed.status.success(), "{listed:?}");
  let production = row(&listed.stdout, "env_prod");
  assert_eq!(production[2], "production");
  assert_eq!(production[5], "20d");
  assert_eq!(row(&listed.stdout, "env_stage")[2], "staging");
  assert_eq!(last_line(&listed), "2 cached environments");
}

#[test]
fn cache_list_without_a_credential_refuses_to_open_an_existing_cache() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  // The cache your login made, which is the one listed without a token.
  store::save(
    &server,
    TOKEN,
    "login",
    "billing/fresh",
    &cached_runtime("fresh", "env_fresh", Utc::now()),
  )
  .unwrap();
  let output = command(&directory)
    .env_remove("DOPBASE_TOKEN")
    .args(["cache", "list"])
    .output()
    .unwrap();
  assert!(!output.status.success());
  assert!(
    String::from_utf8_lossy(&output.stderr).contains("authentication is required"),
    "{output:?}"
  );
}

#[test]
fn cache_clean_dry_run_lists_only_the_entries_it_would_remove() {
  use super::support::row;
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(
    &server,
    &cached_runtime("old", "env_old", Utc::now() - Duration::days(20)),
  );
  save(&server, &cached_runtime("fresh", "env_fresh", Utc::now()));
  let (_, cache_path, _) = cache_paths(&server);
  let before = fs::read(&cache_path).unwrap();

  let dry = command(&directory)
    .args(["cache", "clean", "--dry-run"])
    .output()
    .unwrap();
  assert!(dry.status.success(), "{dry:?}");
  assert_eq!(row(&dry.stdout, "env_old")[2], "old");
  assert!(!String::from_utf8_lossy(&dry.stdout).contains("env_fresh"));
  assert_eq!(
    last_line(&dry),
    "Dry run: 1 encrypted runtime cache entry would be removed."
  );
  assert_eq!(fs::read(&cache_path).unwrap(), before);
}

#[test]
fn cache_clean_with_nothing_old_enough_finishes_without_asking() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(&server, &cached_runtime("fresh", "env_fresh", Utc::now()));
  let (_, cache_path, _) = cache_paths(&server);
  let before = fs::read(&cache_path).unwrap();

  let clean = command(&directory)
    .args(["cache", "clean"])
    .output()
    .unwrap();
  assert!(clean.status.success(), "{clean:?}");
  assert!(!String::from_utf8_lossy(&clean.stdout).contains("env_fresh"));
  assert_eq!(fs::read(&cache_path).unwrap(), before);
}

#[test]
fn cache_clean_lists_what_it_removed_and_counts_what_remains() {
  use super::support::row;
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  for (environment, id) in [("old", "env_old"), ("older", "env_older")] {
    save(
      &server,
      &cached_runtime(environment, id, Utc::now() - Duration::days(20)),
    );
  }
  save(&server, &cached_runtime("fresh", "env_fresh", Utc::now()));

  let clean = command(&directory)
    .args(["cache", "clean", "--yes"])
    .output()
    .unwrap();
  assert!(clean.status.success(), "{clean:?}");
  assert_eq!(row(&clean.stdout, "env_old")[2], "old");
  assert_eq!(row(&clean.stdout, "env_older")[2], "older");
  assert!(!String::from_utf8_lossy(&clean.stdout).contains("env_fresh"));
  assert_eq!(
    last_line(&clean),
    "Removed 2 encrypted runtime cache entries. 1 entry remains."
  );
  let snapshot = store::inspect(&server, Some(TOKEN), SLOT, Utc::now()).unwrap();
  assert_eq!(snapshot.entries.len(), 1);
}

#[test]
fn saving_past_sixteen_environments_drops_the_oldest() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let now = Utc::now();
  for index in 0..17 {
    save(
      &server,
      &cached_runtime(
        &format!("env{index:02}"),
        &format!("env_{index:02}"),
        now - Duration::hours(17 - index),
      ),
    );
  }
  let snapshot = store::inspect(&server, Some(TOKEN), SLOT, now).unwrap();
  assert_eq!(snapshot.entries.len(), 16);
  assert!(
    snapshot
      .entries
      .iter()
      .all(|entry| entry.environment_id != "env_00")
  );
}

#[test]
fn removing_no_candidates_reports_what_remains_and_changes_nothing() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(&server, &cached_runtime("one", "env_one", Utc::now()));
  save(&server, &cached_runtime("two", "env_two", Utc::now()));
  let (_, cache_path, _) = cache_paths(&server);
  let before = fs::read(&cache_path).unwrap();

  let removal = store::remove(&server, TOKEN, SLOT, &[], Utc::now()).unwrap();
  assert!(removal.removed.is_empty());
  assert_eq!(removal.remaining_count, 2);
  assert_eq!(fs::read(&cache_path).unwrap(), before);
}

/// Saves one entry, then lets `replace` put something else where the cache
/// document was, and returns why inspecting it failed.
fn inspect_replaced(replace: impl FnOnce(&std::path::Path)) -> String {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  save(&server, &cached_runtime("fresh", "env_fresh", Utc::now()));
  let (_, cache_path, _) = cache_paths(&server);
  fs::remove_file(&cache_path).unwrap();
  replace(&cache_path);
  format!(
    "{:#}",
    store::inspect(&server, Some(TOKEN), SLOT, Utc::now()).unwrap_err()
  )
}

#[test]
fn inspection_refuses_a_cache_over_the_size_limit() {
  let error = inspect_replaced(|path| {
    fs::File::create(path)
      .unwrap()
      .set_len(32 * 1024 * 1024 + 1)
      .unwrap();
  });
  assert!(
    error.contains("exceeded the maximum allowed size"),
    "{error}"
  );
}

#[test]
fn inspection_refuses_a_file_that_is_not_a_run_cache() {
  let error = inspect_replaced(|path| fs::write(path, [b'x'; 64]).unwrap());
  assert!(error.contains("invalid format"), "{error}");
}

#[test]
fn inspection_refuses_a_run_cache_from_another_format_version() {
  let error = inspect_replaced(|path| {
    let mut contents = b"DOPRUN\0\0".to_vec();
    contents.push(3);
    contents.extend([0; 64]);
    fs::write(path, contents).unwrap();
  });
  assert!(error.contains("unsupported version"), "{error}");
}

#[test]
fn inspection_refuses_a_cache_path_that_is_not_a_regular_file() {
  let error = inspect_replaced(|path| fs::create_dir(path).unwrap());
  assert!(error.contains("is not a regular file"), "{error}");
}

#[test]
fn each_credential_on_one_server_keeps_its_own_cache() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory);
  let now = Utc::now();
  for (slot, environment) in [("login", "production"), ("environment", "staging")] {
    store::save(
      &server,
      TOKEN,
      slot,
      &format!("billing/{environment}"),
      &cached_runtime(environment, &format!("env_{environment}"), now),
    )
    .unwrap();
  }

  let listed = |slot| {
    store::inspect(&server, Some(TOKEN), slot, now)
      .unwrap()
      .entries
      .into_iter()
      .map(|entry| entry.environment)
      .collect::<Vec<_>>()
  };
  assert_eq!(listed("login"), ["production"]);
  assert_eq!(listed("environment"), ["staging"]);
}
