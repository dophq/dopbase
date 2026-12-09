use crate::{models::SecretInput, utils::env_layout::valid_key};
use anyhow::{Result, bail};

/// `export KEY='value'` lines. Inside single quotes a POSIX shell reads
/// nothing as code, so `$`, backticks and `\` stay as stored. A `'` can't be
/// escaped inside them, so it closes the quotes, adds `\'` and opens them
/// again. Line breaks need no escaping there.
pub fn render(entries: &[SecretInput]) -> Result<String> {
  let mut output = String::new();
  for entry in entries {
    if !valid_key(&entry.key) {
      bail!("secret {:?} is not a valid shell variable name", entry.key);
    }
    if entry.value.contains('\0') {
      bail!(
        "secret {:?} contains a NUL byte, which shell variables cannot hold",
        entry.key
      );
    }
    output.push_str("export ");
    output.push_str(&entry.key);
    output.push_str("='");
    output.push_str(&entry.value.replace('\'', r"'\''"));
    output.push_str("'\n");
  }
  Ok(output)
}
