use crate::modules::grants::model::ScopeType;
use anstyle::{AnsiColor, Color, Effects, Style};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::{io::Write, path::Path};

const HEADING: Style = Style::new().effects(Effects::BOLD);
const SUCCESS: Style = Style::new().fg_color(Some(Color::Ansi(AnsiColor::Green)));
const INFO: Style = Style::new().fg_color(Some(Color::Ansi(AnsiColor::Blue)));
const WARNING: Style = Style::new().fg_color(Some(Color::Ansi(AnsiColor::Yellow)));

pub(super) fn print_json(value: &Value) -> Result<()> {
  anstream::println!("{}", serde_json::to_string_pretty(value)?);
  Ok(())
}

pub(super) fn print_value(
  json_output: bool,
  value: &Value,
) {
  debug_assert!(
    json_output,
    "human output must use a command-specific renderer"
  );
  print_json(value).expect("serializing a JSON value cannot fail");
}

pub(super) fn print_text(value: &str) {
  anstream::println!("{value}");
}

pub(crate) fn print_raw(value: &str) -> Result<()> {
  let mut stdout = std::io::stdout().lock();
  stdout.write_all(value.as_bytes())?;
  stdout.flush()?;
  Ok(())
}

/// The reader went away before taking everything, as `head` does once it
/// has its lines. Not an error for output nobody is waiting on.
pub(crate) fn is_broken_pipe(error: &anyhow::Error) -> bool {
  error
    .downcast_ref::<std::io::Error>()
    .is_some_and(|error| error.kind() == std::io::ErrorKind::BrokenPipe)
}

/// Where a personal token reaches: the two fields of a token that say so.
/// The rest of the token is left alone, so fields a newer server adds don't
/// matter here.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TokenScope {
  /// Missing on servers that predate scope types.
  #[serde(default)]
  pub scope_type: Option<ScopeType>,
  /// `project` or `project/environment`. Empty for all projects.
  #[serde(default)]
  pub scope_label: String,
}

impl TokenScope {
  pub(super) fn describe(&self) -> String {
    token_scope(self.scope_type, &self.scope_label)
  }
}

/// Where a personal token reaches, for people to read.
pub(super) fn token_scope(
  scope_type: Option<ScopeType>,
  label: &str,
) -> String {
  match scope_type {
    Some(ScopeType::Audit) => "the audit log".into(),
    Some(ScopeType::Project | ScopeType::Environment) if label.is_empty() => {
      "a project or environment that no longer exists".into()
    }
    // Servers that predate scope types name a scope only by its label.
    Some(ScopeType::All) | None if label.is_empty() => "all projects".into(),
    _ => label.to_owned(),
  }
}

pub(super) fn print_success(message: &str) {
  anstream::println!("{SUCCESS}{message}{SUCCESS:#}");
}

pub fn print_info(message: &str) {
  anstream::eprintln!("{INFO}Info:{INFO:#} {message}");
}

pub(super) fn print_warning(message: &str) {
  anstream::eprintln!("{WARNING}Warning:{WARNING:#} {message}");
}

pub(super) fn print_progress(
  step: usize,
  total: usize,
  message: &str,
) {
  anstream::eprintln!("{HEADING}[{step}/{total}]{HEADING:#} {message}");
}

pub(super) fn print_fields(fields: &[(&str, String)]) {
  print_text(&render_fields(fields));
}

pub(super) fn print_table(
  headers: &[&str],
  rows: &[Vec<String>],
  empty_message: &str,
  summary: &str,
) {
  if rows.is_empty() {
    print_text(empty_message);
    return;
  }

  let widths = column_widths(headers, rows);
  let header = render_row(
    &headers
      .iter()
      .map(|value| (*value).to_owned())
      .collect::<Vec<_>>(),
    &widths,
  );
  anstream::println!("{HEADING}{header}{HEADING:#}");
  for row in rows {
    anstream::println!("{}", render_row(row, &widths));
  }
  if !summary.is_empty() {
    anstream::println!("\n{summary}");
  }
}

pub fn render_fields(fields: &[(&str, String)]) -> String {
  let width = fields
    .iter()
    .map(|(label, _)| label.chars().count())
    .max()
    .unwrap_or(0);
  fields
    .iter()
    .map(|(label, value)| format!("{label:<width$}  {value}"))
    .collect::<Vec<_>>()
    .join("\n")
}

pub fn render_table(
  headers: &[&str],
  rows: &[Vec<String>],
) -> String {
  let widths = column_widths(headers, rows);
  std::iter::once(render_row(
    &headers
      .iter()
      .map(|value| (*value).to_owned())
      .collect::<Vec<_>>(),
    &widths,
  ))
  .chain(rows.iter().map(|row| render_row(row, &widths)))
  .collect::<Vec<_>>()
  .join("\n")
}

fn column_widths(
  headers: &[&str],
  rows: &[Vec<String>],
) -> Vec<usize> {
  headers
    .iter()
    .enumerate()
    .map(|(index, header)| {
      rows
        .iter()
        .filter_map(|row| row.get(index))
        .map(|value| value.chars().count())
        .fold(header.chars().count(), usize::max)
    })
    .collect()
}

fn render_row(
  row: &[String],
  widths: &[usize],
) -> String {
  row
    .iter()
    .enumerate()
    .map(|(index, value)| {
      if index + 1 == row.len() {
        value.clone()
      } else {
        // A row with more cells than headers has no width for the extras.
        let padding = widths
          .get(index)
          .copied()
          .unwrap_or_default()
          .saturating_sub(value.chars().count());
        format!("{value}{}", " ".repeat(padding + 3))
      }
    })
    .collect()
}

pub(super) fn string(
  value: &Value,
  field: &str,
) -> String {
  value
    .get(field)
    .and_then(Value::as_str)
    .unwrap_or("-")
    .to_owned()
}

/// Makes text safe to print to a terminal. Control characters, which could
/// move the cursor or rewrite earlier lines, and bidirectional overrides,
/// which could reorder what is shown, each become `?`.
pub(super) fn printable(value: &str) -> String {
  value
    .chars()
    .map(|character| {
      if character.is_control()
        || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
      {
        '?'
      } else {
        character
      }
    })
    .collect()
}

/// Quotes a value for the shell our hints are written for, POSIX shells or
/// PowerShell on Windows, when it holds anything beyond characters that
/// never need quoting.
pub(super) fn shell_quote(value: &str) -> String {
  // In PowerShell `@` can start a splat, `,` builds an array, and `''` is a
  // quote inside single quotes.
  #[cfg(not(windows))]
  const PLAIN: &[u8] = b"@%+=:,./_-";
  #[cfg(windows)]
  const PLAIN: &[u8] = b"%+=:./_-";
  let plain = !value.is_empty()
    && value
      .bytes()
      .all(|byte| byte.is_ascii_alphanumeric() || PLAIN.contains(&byte));
  if plain {
    return value.to_owned();
  }
  #[cfg(not(windows))]
  let quoted = format!("'{}'", value.replace('\'', "'\\''"));
  #[cfg(windows)]
  let quoted = format!("'{}'", value.replace('\'', "''"));
  quoted
}

pub(super) fn timestamp(
  value: &Value,
  field: &str,
) -> String {
  match value.get(field).and_then(Value::as_str) {
    Some(raw) => DateTime::parse_from_rfc3339(raw)
      .map(|time| {
        time
          .with_timezone(&Utc)
          .format("%Y-%m-%d %H:%M UTC")
          .to_string()
      })
      .unwrap_or_else(|_| raw.to_owned()),
    None => "never".into(),
  }
}

pub(super) fn array(value: &Value) -> &[Value] {
  value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn number(
  value: &Value,
  field: &str,
) -> u64 {
  value.get(field).and_then(Value::as_u64).unwrap_or_default()
}

pub(super) fn write_private(
  path: &Path,
  contents: &[u8],
  force: bool,
) -> Result<()> {
  crate::utils::private_file::write(path, contents, force)
}
