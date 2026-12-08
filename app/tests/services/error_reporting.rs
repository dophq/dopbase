use app::services::error_reporting::{Projects, choose, opens_issue};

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

/// Every 5xx also gets tower-http's "response failed". It must not open an
/// issue of its own next to the error that caused it.
#[test]
fn tower_http_response_failed_opens_no_issue() {
  use tracing_subscriber::{filter::filter_fn, prelude::*};
  let events = sentry::test::with_captured_events(|| {
    let subscriber = tracing_subscriber::registry()
      .with(sentry::integrations::tracing::ErrorLayer::new().with_filter(filter_fn(opens_issue)));
    tracing::subscriber::with_default(subscriber, || {
      tracing::error!(target: "tower_http::trace::on_failure", "response failed");
      tracing::error!(target: "app::modules::secrets", "database failed");
      tracing::warn!(target: "app::modules::secrets", "slow query");
    });
  });

  let messages: Vec<_> = events
    .iter()
    .map(|event| event.message.as_deref())
    .collect();
  assert_eq!(messages, [Some("database failed")]);
}
