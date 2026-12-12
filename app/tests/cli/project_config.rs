use app::cli::project_config::{SCHEMA_URL, canonical, current_branch, find, match_branch};
use std::{collections::BTreeMap, fs, path::Path};
use tempfile::TempDir;

/// A data directory outside the tree being searched, so its global
/// `dopbase.toml` never gets in the way.
fn global(directory: &TempDir) -> std::path::PathBuf {
  directory.path().join("home/.dopbase/dopbase.toml")
}

fn write(
  path: &Path,
  text: &str,
) {
  fs::create_dir_all(path.parent().unwrap()).unwrap();
  fs::write(path, text).unwrap();
}

#[test]
fn the_file_is_found_from_a_subfolder() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(
    &repo.join("dopbase.json"),
    r#"{"server":"https://secrets.example.com","project":"payment-service","environment":"development"}"#,
  );
  let nested = repo.join("src/api");
  fs::create_dir_all(&nested).unwrap();

  let file = find(&nested, &global(&directory)).unwrap().unwrap();
  assert_eq!(file.folder, canonical(&repo));
  assert_eq!(file.settings.project.as_deref(), Some("payment-service"));
  assert_eq!(file.settings.environment.as_deref(), Some("development"));
}

#[cfg(windows)]
#[test]
fn a_found_folder_is_named_without_the_verbatim_prefix() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(
    &repo.join("dopbase.json"),
    r#"{"project":"payment-service"}"#,
  );

  let file = find(&repo, &global(&directory)).unwrap().unwrap();
  let verbatim = fs::canonicalize(&repo).unwrap();
  let plain = verbatim
    .to_str()
    .unwrap()
    .strip_prefix(r"\\?\")
    .expect("Windows canonicalizes to a verbatim path");
  assert_eq!(file.folder, Path::new(plain));
  assert_eq!(file.path, Path::new(plain).join("dopbase.json"));
}

#[test]
fn the_nearest_file_wins() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(&repo.join("dopbase.toml"), "project = 'outer'\n");
  write(&repo.join("service/dopbase.toml"), "project = 'inner'\n");

  let file = find(&repo.join("service"), &global(&directory))
    .unwrap()
    .unwrap();
  assert_eq!(file.settings.project.as_deref(), Some("inner"));
}

#[test]
fn toml_wins_over_json_in_one_folder_and_names_the_json() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(&repo.join("dopbase.toml"), "project = 'from-toml'\n");
  write(&repo.join("dopbase.json"), r#"{"project":"from-json"}"#);

  let file = find(&repo, &global(&directory)).unwrap().unwrap();
  assert_eq!(file.settings.project.as_deref(), Some("from-toml"));
  assert_eq!(file.ignored, Some(canonical(&repo).join("dopbase.json")));
}

#[test]
fn an_unknown_key_fails_with_its_name_and_the_path() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(&repo.join("dopbase.json"), r#"{"enviroment":"dev"}"#);

  let error = format!("{:#}", find(&repo, &global(&directory)).unwrap_err());
  assert!(error.contains("dopbase.json"), "{error}");
  assert!(error.contains("enviroment"), "{error}");
}

#[test]
fn the_schema_key_is_accepted() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(
    &repo.join("dopbase.json"),
    r#"{"$schema":"https://docs.dopbase.com/schema/dopbase.json","project":"api"}"#,
  );

  let file = find(&repo, &global(&directory)).unwrap().unwrap();
  assert_eq!(file.settings.project.as_deref(), Some("api"));
}

#[test]
fn the_global_file_is_never_a_project_file() {
  let directory = TempDir::new().unwrap();
  let data_dir = directory.path().join("home/.dopbase");
  write(&data_dir.join("dopbase.toml"), "version = 2\n");

  assert!(find(&data_dir, &global(&directory)).unwrap().is_none());
}

#[test]
fn a_folder_without_a_file_has_none() {
  let directory = TempDir::new().unwrap();

  assert!(
    find(directory.path(), &global(&directory))
      .unwrap()
      .is_none()
  );
}

#[test]
fn a_branch_matches_its_full_name_before_its_last_segment() {
  let branches = BTreeMap::from([
    ("staging".to_owned(), "staging".to_owned()),
    ("release/staging".to_owned(), "release-candidate".to_owned()),
  ]);

  assert_eq!(
    match_branch(&branches, "release/staging"),
    Some("release-candidate")
  );
  assert_eq!(match_branch(&branches, "hotfix/staging"), Some("staging"));
  assert_eq!(match_branch(&branches, "feature/login"), None);
}

#[test]
fn the_branch_is_read_from_head() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(&repo.join(".git/HEAD"), "ref: refs/heads/release/staging\n");
  fs::create_dir_all(repo.join("src")).unwrap();

  assert_eq!(
    current_branch(&repo.join("src")).as_deref(),
    Some("release/staging")
  );
}

#[test]
fn a_detached_head_has_no_branch() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(
    &repo.join(".git/HEAD"),
    "0123456789abcdef0123456789abcdef01234567\n",
  );

  assert_eq!(current_branch(&repo), None);
}

#[test]
fn a_worktree_follows_its_gitdir_line() {
  let directory = TempDir::new().unwrap();
  let worktree = directory.path().join("worktree");
  let git_dir = directory.path().join("repo/.git/worktrees/feature");
  write(&git_dir.join("HEAD"), "ref: refs/heads/main\n");
  write(
    &worktree.join(".git"),
    &format!("gitdir: {}\n", git_dir.display()),
  );

  assert_eq!(current_branch(&worktree).as_deref(), Some("main"));
}

#[test]
fn the_branch_map_picks_the_environment_for_the_checked_out_branch() {
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(&repo.join(".git/HEAD"), "ref: refs/heads/main\n");
  write(
    &repo.join("dopbase.toml"),
    "project = 'api'\nenvironment = 'development'\n[branches]\nmain = 'production'\n",
  );

  let file = find(&repo, &global(&directory)).unwrap().unwrap();
  assert_eq!(
    file.branch_environment(),
    Some(("main".to_owned(), "production"))
  );
}

fn published_schema() -> serde_json::Value {
  let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/schema/dopbase.json");
  serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_key_the_published_schema_lists_is_read() {
  let schema = published_schema();
  let mut document = serde_json::Map::new();
  for (key, property) in schema["properties"].as_object().unwrap() {
    let value = property["examples"]
      .get(0)
      .cloned()
      .unwrap_or_else(|| serde_json::json!("https://docs.dopbase.com/schema/dopbase.json"));
    document.insert(key.clone(), value);
  }
  let directory = TempDir::new().unwrap();
  let repo = directory.path().join("repo");
  write(
    &repo.join("dopbase.json"),
    &serde_json::Value::Object(document).to_string(),
  );

  let settings = find(&repo, &global(&directory)).unwrap().unwrap().settings;
  assert_eq!(
    settings.server.as_deref(),
    Some("https://example.dopbase.dev")
  );
  assert_eq!(settings.project.as_deref(), Some("payment-service"));
  assert_eq!(settings.environment.as_deref(), Some("development"));
  assert_eq!(
    settings.branches,
    BTreeMap::from([
      ("main".to_owned(), "production".to_owned()),
      ("staging".to_owned(), "staging".to_owned()),
    ])
  );
}

#[test]
fn new_project_files_point_at_the_published_schema() {
  assert_eq!(published_schema()["$id"], SCHEMA_URL);
}
