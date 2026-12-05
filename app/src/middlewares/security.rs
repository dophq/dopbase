use crate::constants::api;
use axum::{
  extract::State,
  http::{HeaderName, HeaderValue, header},
  middleware::Next,
  response::Response,
};

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self'; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'";

/// The policy for every response. With error reporting on, the web UI also
/// sends to the ingest origin of its Sentry project. A DSN that doesn't
/// parse keeps the strict policy, so the UI's reports are blocked rather
/// than the policy opened wider.
pub fn content_security_policy(ui_dsn: Option<&str>) -> HeaderValue {
  ui_dsn
    .and_then(|dsn| url::Url::parse(dsn).ok())
    .map(|dsn| dsn.origin())
    .filter(url::Origin::is_tuple)
    .and_then(|ingest| {
      let connect = format!("connect-src 'self' {}", ingest.ascii_serialization());
      HeaderValue::try_from(CONTENT_SECURITY_POLICY.replacen("connect-src 'self'", &connect, 1))
        .ok()
    })
    .unwrap_or(HeaderValue::from_static(CONTENT_SECURITY_POLICY))
}

/// Add browser hardening headers to every response and prevent API responses
/// from being stored by caches.
pub async fn headers(
  State(policy): State<HeaderValue>,
  request: axum::extract::Request,
  next: Next,
) -> Response {
  let is_api = request.uri().path().starts_with(api::PREFIX);
  let mut response = next.run(request).await;
  let headers = response.headers_mut();
  let mut insert_if_absent = |name: HeaderName, value: HeaderValue| {
    headers.entry(name).or_insert(value);
  };
  insert_if_absent(
    header::X_CONTENT_TYPE_OPTIONS,
    HeaderValue::from_static("nosniff"),
  );
  insert_if_absent(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
  insert_if_absent(
    header::REFERRER_POLICY,
    HeaderValue::from_static("no-referrer"),
  );
  insert_if_absent(header::CONTENT_SECURITY_POLICY, policy);
  if is_api {
    insert_if_absent(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
  }
  response
}
