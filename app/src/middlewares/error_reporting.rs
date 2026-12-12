//! One Sentry transaction per request, named by method and route only.
//!
//! sentry-tower's `SentryHttpLayer` attaches the full URL and the request
//! headers to every transaction, and the Rust SDK has no hook to scrub
//! transactions before they leave. A URL here can hold a setup token or a
//! single sign-on code, so this middleware records neither.

use axum::{
  extract::{MatchedPath, Request},
  http::StatusCode,
  middleware::Next,
  response::Response,
};
use sentry::protocol::SpanStatus;

/// Must run inside `NewSentryLayer`, which gives each request its own hub,
/// so the span set here belongs to this request alone.
pub async fn transaction(
  request: Request,
  next: Next,
) -> Response {
  // Requests no route matched are web UI pages and assets, plus API paths
  // that don't exist, which land here too. Their paths can name projects,
  // environments and secrets, so none of them is recorded.
  let route = request
    .extensions()
    .get::<MatchedPath>()
    .map_or("web UI", MatchedPath::as_str);
  let name = format!("{} {route}", request.method());
  // Continues a trace the web UI started, from its `sentry-trace` and
  // `baggage` headers. The headers themselves are not recorded.
  let context = sentry::TransactionContext::continue_from_headers(
    &name,
    "http.server",
    request
      .headers()
      .iter()
      .filter_map(|(header, value)| Some((header.as_str(), value.to_str().ok()?))),
  );
  let transaction = sentry::start_transaction(context);
  sentry::configure_scope(|scope| scope.set_span(Some(transaction.clone().into())));
  let response = next.run(request).await;
  transaction.set_status(span_status(response.status()));
  transaction.finish();
  response
}

fn span_status(status: StatusCode) -> SpanStatus {
  match status {
    StatusCode::UNAUTHORIZED => SpanStatus::Unauthenticated,
    StatusCode::FORBIDDEN => SpanStatus::PermissionDenied,
    StatusCode::NOT_FOUND => SpanStatus::NotFound,
    StatusCode::TOO_MANY_REQUESTS => SpanStatus::ResourceExhausted,
    StatusCode::CONFLICT => SpanStatus::AlreadyExists,
    status if status.is_client_error() => SpanStatus::InvalidArgument,
    StatusCode::SERVICE_UNAVAILABLE => SpanStatus::Unavailable,
    status if status.is_server_error() => SpanStatus::InternalError,
    _ => SpanStatus::Ok,
  }
}
