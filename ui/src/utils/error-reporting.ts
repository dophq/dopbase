import * as Sentry from "@sentry/vue";
import type { App } from "vue";
import type { Router } from "vue-router";
import type { ErrorReportingConfig } from "~/services/bootstrap.api";
import { ApiError } from "~/services/http.client";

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
    beforeSend: (event, hint) =>
      scrubEvent(event, scrub, hint.originalException),
    beforeBreadcrumb: (breadcrumb) => scrubBreadcrumb(breadcrumb, scrub),
    beforeSendSpan: (span) => scrubSpan(span, scrub),
  });
}

/**
 * A URL or path, at the start of the text or after whitespace, a quote, a
 * bracket or `=`. The lead can't be a letter, which keeps tokens such as
 * `Mozilla/5.0` intact.
 */
const URL_OR_PATH =
  /(^|[\s"'“‘(=])(https?:\/\/[^\s"'”’<>()]+|\/[^\s"'”’<>()]*)/g;

/**
 * An attribute the SDK copies into element selectors for click breadcrumbs
 * and web vitals spans. The UI puts secret, project and environment names
 * and the CLI approval code into these. Values aren't escaped, so the match
 * runs to the `"]` that ends the attribute rather than the first quote. A
 * logged element, `[HTMLElement: div[title="..."]]`, closes with one more
 * `]`.
 */
const SELECTOR_ATTRIBUTE =
  /\[(?:aria-label|name|title|alt)="[\s\S]*?"\](?=\[|\]|\s>\s|$)/g;

/**
 * Cuts `text` down to what can leave the browser. Same-origin URLs and
 * paths become their route: page paths the router's pattern
 * (`/projects/:projectRef`), API paths their resource
 * (`/api/v1/environments/*`). Other sites keep only their origin. Element
 * selectors lose the attributes that can hold names, and this server's
 * hostname becomes `[host]`.
 */
export function scrubText(
  text: string,
  router: Router,
  origin: string,
): string {
  const { hostname } = new URL(origin);
  return text
    .replace(
      URL_OR_PATH,
      (_, lead: string, url: string) => lead + routeOf(url, router, origin),
    )
    .replace(SELECTOR_ATTRIBUTE, "")
    .replace(hostPattern(hostname), "[host]");
}

/** The hostname as a whole token, not as part of a longer name. */
function hostPattern(hostname: string): RegExp {
  const escaped = hostname.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`(?<![\\w.-])${escaped}(?![\\w.-])`, "g");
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

/**
 * An API error's message is the server's text, which can name a secret's
 * key (an import error names the duplicate key). Its status and code say
 * what failed without naming anything.
 */
function apiErrorSummary(error: ApiError): string {
  return [error.status, error.firstCode].filter(Boolean).join(" ");
}

function scrubEvent<E extends Sentry.Event>(
  event: E,
  scrub: Scrub,
  original?: unknown,
): E {
  if (event.request?.url) event.request.url = scrub(event.request.url);
  if (event.transaction) event.transaction = scrub(event.transaction);
  if (event.message) event.message = scrub(event.message);
  for (const exception of event.exception?.values ?? []) {
    if (exception.type === "ApiError") {
      exception.value =
        original instanceof ApiError
          ? apiErrorSummary(original)
          : "The request failed.";
    } else if (exception.value) exception.value = scrub(exception.value);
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
  try {
    span.name = scrub(span.name);
    scrubValues(span.attributes, scrub);
  } catch {
    // The SDK sends the span unmodified when this callback throws, so a
    // failure has to clear it here.
    span.name = "/*";
    span.attributes = {};
  }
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
