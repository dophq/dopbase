use anyhow::Context;
use app::cli::failure;
use std::collections::BTreeMap;

#[test]
fn a_local_failure_is_a_cli_error_with_its_cause() {
  let error = Err::<(), _>(std::io::Error::other("disk is full"))
    .context("failed to write out.env")
    .unwrap_err();

  assert_eq!(
    failure::errors(&error),
    BTreeMap::from([(
      "CLI_ERROR".to_owned(),
      "failed to write out.env: disk is full".to_owned()
    )])
  );
}
