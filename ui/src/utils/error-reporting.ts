import * as Sentry from "@sentry/vue";
import type { App } from "vue";
import type { Router } from "vue-router";
import type { ErrorReportingConfig } from "~/services/bootstrap.api";

/**
 * Sends the UI's errors and traces to the Sentry project the server names.
 * The UI shows secret values, so nothing on screen, typed in or sent over
 * HTTP leaves the browser: no replays, no component props, no request data,
 * cookies, headers or user details. Every URL is cut down to its route
 * before it leaves (see `scrubText`).
 */
export function startErrorReporting(
  app: App,
  router: Router,
  config: ErrorReportingConfig,
): void {
  const scrub = (text: string) => scrubText(text, router, location.origin);
  Sentry.init({
    app,
    dsn: config.dsn,
    release: config.release,
    environment: config.environment,
    integrations: [Sentry.browserTracingIntegration({ router })],
    tracesSampleRate: config.tracesSampleRate,
    // The SDK default attaches the failing component's props, which can
    // hold secret values.
    attachProps: false,
    dataCollection: {
      userInfo: false,
      cookies: false,
      httpHeaders: false,
      httpBodies: [],
      urlQueryParams: false,
    },
    beforeSend: (event) => scrubEvent(event, scrub),
    beforeBreadcrumb: (breadcrumb) => scrubBreadcrumb(breadcrumb, scrub),
    beforeSendSpan: (span) => scrubSpan(span, scrub),
  });
}

/**
 * A URL or path, at the start of the text or after whitespace. Requiring
 * the whitespace keeps tokens such as `Mozilla/5.0` intact.
 */
const URL_OR_PATH = /(^|\s)(https?:\/\/[^\s"'<>]+|\/[^\s"'<>]*)/g;

/**
 * Replaces every URL and path in `text` with its route. Page paths become
 * the router's pattern (`/projects/:projectRef`), API paths keep only their
 * resource (`/api/v1/environments/*`), and other sites keep only their
 * origin. Hostnames, ids, names and query strings never survive.
 */
export function scrubText(
  text: string,
  router: Router,
  origin: string,
): string {
  return text.replace(
    URL_OR_PATH,
    (_, lead: string, url: string) => lead + routeOf(url, router, origin),
  );
}

function routeOf(url: string, router: Router, origin: string): string {
  let parsed: URL;
  try {
    parsed = new URL(url, origin);
  } catch {
    return "/*";
  }
  if (parsed.origin !== origin) return parsed.origin;
  const path = parsed.pathname;
  // Built assets are named by content hash, and a stack frame needs its
  // file name.
  if (path.startsWith("/assets/")) return path;
  const api = /^\/api\/v\d+\/[a-z-]+/.exec(path);
  if (api) return api[0] === path ? path : `${api[0]}/*`;
  if (path.startsWith("/api/")) return "/api/*";
  return router.resolve(path).matched.at(-1)?.path ?? "/*";
}

type Scrub = (text: string) => string;

function scrubEvent<E extends Sentry.Event>(event: E, scrub: Scrub): E {
  if (event.request?.url) event.request.url = scrub(event.request.url);
  if (event.transaction) event.transaction = scrub(event.transaction);
  if (event.message) event.message = scrub(event.message);
  for (const exception of event.exception?.values ?? []) {
    if (exception.value) exception.value = scrub(exception.value);
    for (const frame of exception.stacktrace?.frames ?? []) {
      if (frame.filename) frame.filename = scrub(frame.filename);
      if (frame.abs_path) frame.abs_path = scrub(frame.abs_path);
    }
  }
  // Sentry finds a frame's source map through the image whose file matches
  // the frame's, so both are scrubbed alike.
  for (const image of event.debug_meta?.images ?? []) {
    if ("code_file" in image && image.code_file) {
      image.code_file = scrub(image.code_file);
    }
  }
  event.breadcrumbs = event.breadcrumbs?.map((crumb) =>
    scrubBreadcrumb(crumb, scrub),
  );
  return event;
}

function scrubBreadcrumb(
  breadcrumb: Sentry.Breadcrumb,
  scrub: Scrub,
): Sentry.Breadcrumb {
  if (breadcrumb.message) breadcrumb.message = scrub(breadcrumb.message);
  if (breadcrumb.data) scrubValues(breadcrumb.data, scrub);
  return breadcrumb;
}

type Span = Parameters<NonNullable<Sentry.BrowserOptions["beforeSendSpan"]>>[0];

function scrubSpan(span: Span, scrub: Scrub): Span {
  span.name = scrub(span.name);
  scrubValues(span.attributes, scrub);
  return span;
}

/**
 * Scrubs string values in place, one level down. Span attributes come
 * either bare or as `{ value, unit }`, so both are covered.
 */
function scrubValues(values: Record<string, unknown>, scrub: Scrub): void {
  for (const [key, value] of Object.entries(values)) {
    if (typeof value === "string") {
      values[key] = scrub(value);
    } else if (Array.isArray(value)) {
      values[key] = value.map((item: unknown) =>
        typeof item === "string" ? scrub(item) : item,
      );
    } else if (isAttributeObject(value)) {
      value.value = scrub(value.value);
    }
  }
}

function isAttributeObject(value: unknown): value is { value: string } {
  return (
    typeof value === "object" &&
    value !== null &&
    "value" in value &&
    typeof value.value === "string"
  );
}
