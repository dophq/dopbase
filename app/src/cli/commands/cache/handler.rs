use super::{
  args::{CacheAge, CacheCleanArgs, CacheCommand},
  store::{self, CacheMetadata},
};
use crate::cli::{client, local_config::ResolvedServer, output, prompt};
use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::json;

pub fn execute(
  command: CacheCommand,
  server: &ResolvedServer,
  json_output: bool,
) -> Result<i32> {
  match command {
    CacheCommand::List => list(server, json_output),
    CacheCommand::Clean(args) => clean(server, args, json_output),
  }
}

fn list(
  server: &ResolvedServer,
  json_output: bool,
) -> Result<i32> {
  let (token, slot) = cache_credential(server)?;
  let snapshot = store::inspect(server, token.as_deref(), &slot, Utc::now())?;
  if json_output {
    output::print_json(&json!({
      "server": snapshot.server,
      "entry_count": snapshot.entries.len(),
      "entries": snapshot.entries,
    }))?;
  } else {
    let empty_message = format!(
      "No encrypted runtime cache entries found for {}.",
      snapshot.server
    );
    print_entries(
      &snapshot.server,
      &snapshot.entries,
      &empty_message,
      &cached_environment_count(snapshot.entries.len()),
    );
  }
  Ok(0)
}

fn clean(
  server: &ResolvedServer,
  args: CacheCleanArgs,
  json_output: bool,
) -> Result<i32> {
  let (token, slot) = cache_credential(server)?;
  let now = Utc::now();
  let snapshot = store::inspect(server, token.as_deref(), &slot, now)?;
  let age = args.older_than.unwrap_or_default();
  let matches = snapshot
    .entries
    .iter()
    .filter(|entry| args.all || entry.is_older_than(now, age.seconds()))
    .cloned()
    .collect::<Vec<_>>();

  if args.dry_run {
    print_clean_result(
      json_output,
      &snapshot.server,
      true,
      args.all,
      &age,
      &matches,
      matches.len(),
      0,
      snapshot.entries.len(),
    )?;
    return Ok(0);
  }

  if matches.is_empty() {
    print_clean_result(
      json_output,
      &snapshot.server,
      false,
      args.all,
      &age,
      &matches,
      0,
      0,
      snapshot.entries.len(),
    )?;
    return Ok(0);
  }

  prompt::confirm(&format!("Remove {}?", entry_count(matches.len())), args.yes)?;
  let token = token.as_deref().context(
    "Dopbase authentication is required to unlock the encrypted runtime cache. Run `dopbase login` first or set DOPBASE_TOKEN.",
  )?;
  let candidates = matches
    .iter()
    .map(CacheMetadata::candidate)
    .collect::<Vec<_>>();
  let removal = store::remove(server, token, &slot, &candidates, Utc::now())?;
  print_clean_result(
    json_output,
    &snapshot.server,
    false,
    args.all,
    &age,
    &removal.removed,
    matches.len(),
    removal.removed.len(),
    removal.remaining_count,
  )?;
  Ok(0)
}

/// The credential that unlocks this folder's cache, and the cache it names.
/// The cache is local, so no token is sent anywhere and no server needs
/// confirming. With no cache at all the credential isn't read, so a missing
/// or broken one doesn't stop `cache list` from saying the cache is empty.
fn cache_credential(server: &ResolvedServer) -> Result<(Option<String>, String)> {
  let mut any_cache = false;
  for slot in client::cache_slots(server) {
    any_cache |= store::has_document(server, &slot)?;
  }
  if !any_cache {
    return Ok((None, client::LOGIN_CACHE_SLOT.into()));
  }
  let credential = client::saved_credential(server)?;
  let slot = credential.cache_slot();
  if store::has_document(server, &slot)? {
    Ok((credential.token, slot))
  } else {
    Ok((None, slot))
  }
}

#[allow(clippy::too_many_arguments)]
fn print_clean_result(
  json_output: bool,
  server_url: &str,
  dry_run: bool,
  all: bool,
  age: &CacheAge,
  entries: &[CacheMetadata],
  matched_count: usize,
  removed_count: usize,
  remaining_count: usize,
) -> Result<()> {
  if json_output {
    output::print_json(&json!({
      "server": server_url,
      "dry_run": dry_run,
      "all": all,
      "older_than": if all { None } else { Some(age.to_string()) },
      "matched_count": matched_count,
      "removed_count": removed_count,
      "remaining_count": remaining_count,
      "entries": entries,
    }))?;
  } else if dry_run {
    print_entries(
      server_url,
      entries,
      "No encrypted runtime cache entries would be removed.",
      &format!("Dry run: {} would be removed.", entry_count(entries.len())),
    );
  } else if removed_count == 0 {
    output::print_text("No encrypted runtime cache entries were removed.");
  } else {
    print_entries(
      server_url,
      entries,
      "No encrypted runtime cache entries were removed.",
      &format!(
        "Removed {}. {}",
        entry_count(removed_count),
        remaining_count_label(remaining_count)
      ),
    );
  }
  Ok(())
}

fn cached_environment_count(count: usize) -> String {
  if count == 1 {
    "1 cached environment".into()
  } else {
    format!("{count} cached environments")
  }
}

fn remaining_count_label(count: usize) -> String {
  if count == 1 {
    "1 entry remains.".into()
  } else {
    format!("{count} entries remain.")
  }
}

fn entry_count(count: usize) -> String {
  if count == 1 {
    "1 encrypted runtime cache entry".into()
  } else {
    format!("{count} encrypted runtime cache entries")
  }
}

fn print_entries(
  server_url: &str,
  entries: &[CacheMetadata],
  empty_message: &str,
  summary: &str,
) {
  let rows = entries
    .iter()
    .map(|entry| {
      vec![
        server_url.to_owned(),
        entry.project.clone(),
        entry.environment.clone(),
        entry.environment_id.clone(),
        entry.fetched_at.clone(),
        entry.age.clone(),
        entry.aliases.join(", "),
      ]
    })
    .collect::<Vec<_>>();
  output::print_table(
    &[
      "SERVER",
      "PROJECT",
      "ENVIRONMENT",
      "ID",
      "FETCHED",
      "AGE",
      "ALIASES",
    ],
    &rows,
    empty_message,
    summary,
  );
}
