//! What a failed command prints with `--json`.

use std::collections::BTreeMap;

use super::client;
use crate::{constants::errors::CLI_ERROR, http::ErrorBody};

/// The codes and messages for `error`: the server's own when it refused the
/// request, or `CLI_ERROR` with the whole cause chain.
pub fn errors(error: &anyhow::Error) -> BTreeMap<String, String> {
  client::response_codes(error)
    .cloned()
    .unwrap_or_else(|| single(CLI_ERROR, format!("{error:#}")))
}

pub fn single(
  code: &str,
  message: String,
) -> BTreeMap<String, String> {
  BTreeMap::from([(code.to_owned(), message)])
}

/// Prints the API's error envelope to stderr on one line. Warnings may come
/// before it, so scripts read the last line: print nothing after it.
pub fn print_json(error: BTreeMap<String, String>) {
  let body = ErrorBody {
    success: false,
    error,
  };
  match serde_json::to_string(&body) {
    Ok(line) => eprintln!("{line}"),
    Err(reason) => eprintln!("could not write the error as JSON: {reason}"),
  }
}
