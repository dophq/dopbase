use super::*;

/// A server transaction names the request by method and route only. Its
/// path can name projects and secrets, its query can hold a setup token or
/// a single sign-on code, and a cookie holds the session.
#[test]
fn a_server_transaction_carries_only_the_method_and_route() {
  // Sentry's test hub belongs to one thread, so the requests run on it.
  let runtime = tokio::runtime::Builder::new_current_thread()
    .enable_all()
    .build()
    .unwrap();
  let directory = TempDir::new().unwrap();
  let config = ServerConfig {
    data_dir: directory.path().to_path_buf(),
    database_url: format!("sqlite://{}", directory.path().join("dopbase.db").display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: directory.path().join("master.key"),
    },
    error_reporting: Some(app::services::error_reporting::Projects {
      server: "https://key@o1.ingest.sentry.test/1",
      ui: "https://key@o1.ingest.sentry.test/2",
    }),
    ..ServerConfig::default()
  };
  let router =
    runtime.block_on(async { server::router(server::build_setup_state(config).await.unwrap()) });

  let envelopes = sentry::test::with_captured_envelopes_options(
    || {
      runtime.block_on(async {
        let request = Request::builder()
          .uri("/api/v1/projects/payments-vault?code=sso-code-4821")
          .header(header::COOKIE, "dopbase_session=session-cookie-77")
          .body(Body::empty())
          .unwrap();
        router.clone().oneshot(request).await.unwrap();
      });
    },
    sentry::ClientOptions::new().traces_sample_rate(1.0),
  );

  let names: Vec<_> = envelopes
    .iter()
    .flat_map(|envelope| envelope.items())
    .filter_map(|item| match item {
      sentry::protocol::EnvelopeItem::Transaction(transaction) => transaction.name.as_deref(),
      _ => None,
    })
    .collect();
  assert_eq!(names, ["GET /api/v1/projects/{project_ref}"]);
  let sent = format!("{envelopes:?}");
  for private in ["payments-vault", "sso-code-4821", "session-cookie-77"] {
    assert!(!sent.contains(private), "{private} reached Sentry");
  }
}
