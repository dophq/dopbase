use app::services::error_reporting::{Projects, choose};

const PROJECTS: Projects = Projects {
  server: "https://key@o1.ingest.sentry.test/1",
  ui: "https://key@o1.ingest.sentry.test/2",
};

#[test]
fn an_official_binary_reports_unless_turned_off() {
  assert_eq!(choose(Some(PROJECTS), None), Ok(Some(PROJECTS)));
  assert_eq!(choose(Some(PROJECTS), Some("true")), Ok(Some(PROJECTS)));
  assert_eq!(choose(Some(PROJECTS), Some("false")), Ok(None));
}

#[test]
fn a_setting_that_is_not_a_bool_is_rejected_in_any_binary() {
  assert!(choose(Some(PROJECTS), Some("yes")).is_err());
  assert!(choose(None, Some("")).is_err());
}
