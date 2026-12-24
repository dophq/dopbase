//! The project file: a `dopbase.toml` or `dopbase.json` in a repository that
//! picks the server, project and environment for commands run inside it.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
  collections::BTreeMap,
  fs,
  path::{Path, PathBuf},
};

pub const PROJECT_FILE_TOML: &str = "dopbase.toml";
pub const PROJECT_FILE_JSON: &str = "dopbase.json";
/// Editors use it to check and complete the file.
pub const SCHEMA_URL: &str = "https://docs.dopbase.com/schema/dopbase.json";

/// What a project file sets. Unknown keys are refused, so a typo such as
/// `enviroment` fails with its name instead of being ignored.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectSettings {
  /// Editors read it to validate the file. Dopbase doesn't.
  #[serde(rename = "$schema", default)]
  pub schema: Option<String>,
  pub server: Option<String>,
  pub project: Option<String>,
  pub environment: Option<String>,
  /// Git branch name to environment. A branch matches on its full name
  /// first, then on its last segment, so `release/staging` uses `staging`.
  #[serde(default)]
  pub branches: BTreeMap<String, String>,
}

/// The project file that applies to a folder.
#[derive(Clone, Debug)]
pub struct ProjectFile {
  pub path: PathBuf,
  /// The folder that holds the file. A folder token is saved for it.
  pub folder: PathBuf,
  pub settings: ProjectSettings,
  /// A `dopbase.json` beside the `dopbase.toml` that won.
  pub ignored: Option<PathBuf>,
}

impl ProjectFile {
  /// The environment the current git branch maps to, with the branch name.
  pub fn branch_environment(&self) -> Option<(String, &str)> {
    if self.settings.branches.is_empty() {
      return None;
    }
    let branch = current_branch(&self.folder)?;
    let environment = match_branch(&self.settings.branches, &branch)?;
    Some((branch, environment))
  }
}

/// Finds the nearest project file from `start` upward. `skip` is the global
/// `dopbase.toml`, which shares the name and is never a project file.
pub fn find(
  start: &Path,
  skip: &Path,
) -> Result<Option<ProjectFile>> {
  let start = canonical(start);
  let skip = canonical(skip);
  for folder in start.ancestors() {
    let toml_path = folder.join(PROJECT_FILE_TOML);
    let json_path = folder.join(PROJECT_FILE_JSON);
    let has_toml = toml_path.is_file() && toml_path != skip;
    let has_json = json_path.is_file();
    if has_toml {
      return Ok(Some(ProjectFile {
        settings: parse_toml(&toml_path)?,
        path: toml_path,
        folder: folder.to_path_buf(),
        ignored: has_json.then_some(json_path),
      }));
    }
    if has_json {
      return Ok(Some(ProjectFile {
        settings: parse_json(&json_path)?,
        path: json_path,
        folder: folder.to_path_buf(),
        ignored: None,
      }));
    }
  }
  Ok(None)
}

/// The path with symlinks resolved, so one folder always gets one name.
/// macOS reaches temporary folders through `/var`, a link to `/private/var`.
pub fn canonical(path: &Path) -> PathBuf {
  match fs::canonicalize(path) {
    Ok(resolved) => without_verbatim_prefix(resolved),
    Err(_) => path.to_path_buf(),
  }
}

/// Windows returns canonical paths as `\\?\C:\...`. People never type that
/// form, and it would show up in every message that names the folder, so a
/// drive path goes back to `C:\...`. Past `MAX_PATH` only the prefixed form
/// opens, so a longer path keeps it.
#[cfg(windows)]
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
  use std::path::{Component, Prefix};
  const MAX_PATH: usize = 260;
  let mut components = path.components();
  let Some(Component::Prefix(prefix)) = components.next() else {
    return path;
  };
  let Prefix::VerbatimDisk(drive) = prefix.kind() else {
    return path;
  };
  let mut plain = PathBuf::from(format!("{}:\\", char::from(drive)));
  plain.extend(components.filter(|component| *component != Component::RootDir));
  if plain.as_os_str().len() < MAX_PATH {
    plain
  } else {
    path
  }
}

#[cfg(not(windows))]
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
  path
}

fn parse_toml(path: &Path) -> Result<ProjectSettings> {
  let text = read(path)?;
  toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))
}

fn parse_json(path: &Path) -> Result<ProjectSettings> {
  let text = read(path)?;
  serde_json::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))
}

fn read(path: &Path) -> Result<String> {
  fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))
}

/// The branch the repository holding `folder` has checked out. `None` when
/// the folder isn't in a repository or HEAD is detached. Reads `.git/HEAD`
/// itself, so git doesn't have to be installed.
pub fn current_branch(folder: &Path) -> Option<String> {
  let git_dir = folder.ancestors().find_map(git_dir)?;
  let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
  head
    .trim_end()
    .strip_prefix("ref: refs/heads/")
    .filter(|branch| !branch.is_empty())
    .map(str::to_owned)
}

/// The git directory for a working tree at `folder`. A worktree or a
/// submodule has a `.git` file that points at it with a `gitdir:` line.
fn git_dir(folder: &Path) -> Option<PathBuf> {
  let dot_git = folder.join(".git");
  if dot_git.is_dir() {
    return Some(dot_git);
  }
  let text = fs::read_to_string(&dot_git).ok()?;
  let target = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
  Some(folder.join(target.trim()))
}

/// The environment for `branch`: its full name first, then its last segment.
pub fn match_branch<'a>(
  branches: &'a BTreeMap<String, String>,
  branch: &str,
) -> Option<&'a str> {
  branches
    .get(branch)
    .or_else(|| branches.get(branch.rsplit('/').next()?))
    .map(String::as_str)
}

/// The project file already in `folder`, if there is one.
pub fn file_in(folder: &Path) -> Option<PathBuf> {
  [PROJECT_FILE_TOML, PROJECT_FILE_JSON]
    .into_iter()
    .map(|name| folder.join(name))
    .find(|path| path.is_file())
}

/// The order keys appear in a new `dopbase.json`.
#[derive(Serialize)]
struct NewProjectFile<'a> {
  #[serde(rename = "$schema")]
  schema: &'a str,
  server: &'a str,
  project: &'a str,
  environment: &'a str,
}

/// A `dopbase.json` that links a folder to `project/environment` on
/// `server`.
pub fn render_json(
  server: &str,
  project: &str,
  environment: &str,
) -> Result<String> {
  let mut text = serde_json::to_string_pretty(&NewProjectFile {
    schema: SCHEMA_URL,
    server,
    project,
    environment,
  })?;
  text.push('\n');
  Ok(text)
}

/// The keys of [`NewProjectFile`] that go in a `dopbase.toml`. Editors have
/// no use for `$schema` there.
#[derive(Serialize)]
struct LinkKeys<'a> {
  server: &'a str,
  project: &'a str,
  environment: &'a str,
}

/// The lines that link a folder to `project/environment` on `server`, to set
/// in a `dopbase.toml`.
pub fn render_toml(
  server: &str,
  project: &str,
  environment: &str,
) -> Result<String> {
  Ok(toml::to_string(&LinkKeys {
    server,
    project,
    environment,
  })?)
}
