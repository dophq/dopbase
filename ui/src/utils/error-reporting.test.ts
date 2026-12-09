import * as Sentry from "@sentry/vue";
import { createApp } from "vue";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { router } from "~/router";
import { ApiError } from "~/services/http.client";
import { scrubText, startErrorReporting } from "./error-reporting";

vi.mock("@sentry/vue", () => ({
  init: vi.fn(),
  browserTracingIntegration: vi.fn(() => ({ name: "BrowserTracing" })),
}));

const ORIGIN = "https://vault.acme.test";

describe("scrubText", () => {
  it("turns a page URL into its route pattern", () => {
    expect(
      scrubText(
        `${ORIGIN}/projects/payments/prod/secrets?tab=raw`,
        router,
        ORIGIN,
      ),
    ).toBe("/projects/:projectRef/:environmentName/secrets");
  });

  it("keeps only the resource of an API path", () => {
    expect(
      scrubText(
        "GET /api/v1/environments/env_1/secrets/DB_URL",
        router,
        ORIGIN,
      ),
    ).toBe("GET /api/v1/environments/*");
  });

  it("keeps an API path that names only its resource", () => {
    expect(scrubText("/api/v1/agents?actor=root", router, ORIGIN)).toBe(
      "/api/v1/agents",
    );
  });

  it("keeps only the origin of another site", () => {
    expect(
      scrubText("https://docs.dopbase.com/guide/secrets?x=1", router, ORIGIN),
    ).toBe("https://docs.dopbase.com");
  });

  it("keeps built asset paths so stack frames still name their file", () => {
    expect(scrubText(`${ORIGIN}/assets/index-b5Sm.js`, router, ORIGIN)).toBe(
      "/assets/index-b5Sm.js",
    );
  });

  it("cuts a quoted URL down to its route", () => {
    expect(
      scrubText(
        `blocked “${ORIGIN}/projects/payments/prod/secrets”`,
        router,
        ORIGIN,
      ),
    ).toBe("blocked “/projects/:projectRef/:environmentName/secrets”");
  });

  it("drops the attributes that can name a secret from an element selector", () => {
    expect(
      scrubText(
        'td.px-2 > button.inline-flex[aria-label="Reveal STRIPE_KEY"][type="button"][title="Copy STRIPE_KEY"]',
        router,
        ORIGIN,
      ),
    ).toBe('td.px-2 > button.inline-flex[type="button"]');
  });

  it("drops those attributes from an element logged inside other text", () => {
    expect(
      scrubText(
        'Clicked [HTMLElement: button[title="Delete payments?"]] twice',
        router,
        ORIGIN,
      ),
    ).toBe("Clicked [HTMLElement: button] twice");
  });

  it("replaces this server's hostname", () => {
    expect(scrubText("GET vault.acme.test", router, ORIGIN)).toBe("GET [host]");
  });

  it("leaves slashes inside words alone", () => {
    expect(scrubText("Mozilla/5.0 and/or 1/2", router, ORIGIN)).toBe(
      "Mozilla/5.0 and/or 1/2",
    );
  });
});

describe("startErrorReporting", () => {
  type Options = NonNullable<Parameters<typeof Sentry.init>[0]>;

  function start(): Options {
    startErrorReporting(createApp({}), router, {
      dsn: "https://key@o1.ingest.sentry.io/1",
      release: "dopbase@0.0.0",
      environment: "test",
      tracesSampleRate: 1,
    });
    return vi.mocked(Sentry.init).mock.calls[0]![0]!;
  }

  beforeEach(() => vi.mocked(Sentry.init).mockClear());

  it("never attaches component props, which can hold secret values", () => {
    expect(start().attachProps).toBe(false);
  });

  it("scrubs the page, the message and the stack of an error", () => {
    const here = location.origin;
    const event = start().beforeSend!(
      {
        type: undefined,
        request: { url: `${here}/projects/payments/prod/secrets` },
        exception: {
          values: [
            {
              value: "GET /api/v1/environments/env_1/secrets failed",
              stacktrace: { frames: [{ abs_path: `${here}/assets/a.js` }] },
            },
          ],
        },
        breadcrumbs: [
          { category: "fetch", data: { url: "/api/v1/backups/nightly" } },
        ],
        debug_meta: {
          images: [
            {
              type: "sourcemap",
              code_file: `${here}/assets/a.js`,
              debug_id: "d",
            },
          ],
        },
      },
      {},
    ) as Sentry.ErrorEvent;

    expect(event.request?.url).toBe(
      "/projects/:projectRef/:environmentName/secrets",
    );
    expect(event.exception?.values?.[0]?.value).toBe(
      "GET /api/v1/environments/* failed",
    );
    expect(
      event.exception?.values?.[0]?.stacktrace?.frames?.[0]?.abs_path,
    ).toBe("/assets/a.js");
    expect(event.breadcrumbs?.[0]?.data?.url).toBe("/api/v1/backups/*");
    // Must match the frame's path, or Sentry can't find the source map.
    expect(event.debug_meta?.images?.[0]).toMatchObject({
      code_file: "/assets/a.js",
    });
  });

  it("sends an API error's code instead of the server's message", () => {
    const error = new ApiError(
      400,
      { SECRET_IMPORT_INVALID: "STRIPE_SECRET_KEY is listed twice." },
      "STRIPE_SECRET_KEY is listed twice.",
    );
    const event = start().beforeSend!(
      {
        type: undefined,
        exception: {
          values: [{ type: "ApiError", value: error.message }],
        },
      },
      { originalException: error },
    ) as Sentry.ErrorEvent;

    expect(event.exception?.values?.[0]?.value).toBe(
      "400 SECRET_IMPORT_INVALID",
    );
  });

  it("scrubs breadcrumbs as they are recorded", () => {
    const crumb = start().beforeBreadcrumb!({
      category: "navigation",
      data: { from: "/projects/payments", to: "/users/usr_1/access" },
    });

    expect(crumb?.data).toEqual({
      from: "/projects/:projectRef",
      to: "/users/:userId/access",
    });
  });

  it("scrubs a span's name and both forms of its attributes", () => {
    const span = start().beforeSendSpan!({
      trace_id: "t",
      span_id: "s",
      name: "GET /api/v1/agents/a1/tokens",
      start_timestamp: 0,
      status: "ok",
      is_segment: false,
      attributes: {
        "url.full": `${location.origin}/api/v1/agents/a1/tokens`,
        "http.query": { value: "/api/v1/agents/a1?actor=root" },
        "http.response.status_code": 200,
      },
    });

    expect(span.name).toBe("GET /api/v1/agents/*");
    expect(span.attributes).toEqual({
      "url.full": "/api/v1/agents/*",
      "http.query": { value: "/api/v1/agents/*" },
      "http.response.status_code": 200,
    });
  });

  it("keeps this server's hostname out of a streamed fetch span", () => {
    const host = location.hostname;
    const span = start().beforeSendSpan!({
      trace_id: "t",
      span_id: "s",
      name: `GET ${host}`,
      start_timestamp: 0,
      status: "ok",
      is_segment: false,
      attributes: {
        "url.full": `${location.origin}/api/v1/agents/a1/tokens`,
        "url.domain": host,
        "server.address": host,
      },
    });

    expect(JSON.stringify(span)).not.toContain(host);
  });

  it("sends nothing from a span it fails to scrub", () => {
    const span = start().beforeSendSpan!({
      trace_id: "t",
      span_id: "s",
      name: "GET /api/v1/agents/a1/tokens",
      start_timestamp: 0,
      status: "ok",
      is_segment: false,
      attributes: {
        "url.full": `${location.origin}/api/v1/agents/a1/tokens`,
        get broken(): string {
          throw new Error("unreadable");
        },
      },
    });

    expect(
      JSON.stringify({ name: span.name, attributes: span.attributes }),
    ).not.toContain("a1");
  });
});
