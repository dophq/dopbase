/* eslint-disable vue/one-component-per-file */
import { createApp, defineComponent, h } from "vue";
import { freshPinia } from "~/tests/pinia";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import * as ssoApi from "~/services/sso.api";
import * as authApi from "~/services/auth.api";
import { ApiError } from "~/services/http.client";

vi.mock("vue-router", () => ({
  useRoute: () => ({ query: {} }),
  useRouter: () => ({ replace: vi.fn() }),
}));
vi.mock("~/services/sso.api");
vi.mock("~/services/auth.api");
vi.mock("~/layouts", async () => {
  const { defineComponent: define, h: render } = await import("vue");
  return {
    DashboardLayout: define({
      setup(_, { slots }) {
        return () => render("div", slots.default?.());
      },
    }),
  };
});

import SsoPage from "./Sso.page.vue";

const empty: ssoApi.SsoSettings = {
  provider: null,
  redirectUri: "https://example.dopbase.dev/api/v1/auth/sso/callback",
  publicUrl: "https://example.dopbase.dev",
  publicUrlSecure: true,
  presets: [
    {
      id: "google",
      label: "Google",
      buttonLabel: "Google",
      issuer: "https://accounts.google.com",
      hint: "Create an OAuth client of type Web application in Google Cloud.",
    },
    {
      id: "generic",
      label: "Other OpenID Connect provider",
      buttonLabel: "SSO",
      issuer: "https://idp.example.com",
      hint: "Use the issuer.",
    },
  ],
};

function configured(
  overrides: Partial<ssoApi.SsoProvider> = {},
): ssoApi.SsoSettings {
  return {
    ...empty,
    provider: {
      id: "sso_1",
      preset: "google",
      displayName: "Google",
      issuer: "https://accounts.google.com",
      clientId: "client",
      enabled: false,
      verifiedAt: null,
      linkedAccounts: 0,
      requireSso: false,
      hidePasswordForm: false,
      passwordlessAccounts: 0,
      updatedAt: "2026-10-24T10:00:00Z",
      ...overrides,
    },
  };
}

let app: ReturnType<typeof createApp> | null = null;

const RouterLinkStub = defineComponent({
  props: { to: { type: [Object, String], required: true } },
  setup(props, { slots, attrs }) {
    return () =>
      h("a", { ...attrs, href: String(props.to) }, slots.default?.());
  },
});

function settle(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve));
}

async function mountPage(settings: ssoApi.SsoSettings): Promise<HTMLElement> {
  vi.mocked(ssoApi.fetchSsoSettings).mockResolvedValue(settings);
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({ render: () => h(SsoPage) });
  app.component("RouterLink", RouterLinkStub);
  app.mount(host);
  await settle();
  return host;
}

function find(host: HTMLElement, id: string): HTMLElement | null {
  return host.querySelector(`[data-testid="${id}"]`);
}

function button(host: HTMLElement, label: string): HTMLButtonElement | null {
  return (
    [...host.querySelectorAll("button")].find(
      (item) => item.textContent?.trim() === label,
    ) ?? null
  );
}

beforeEach(() => {
  freshPinia();
});

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = "";
  vi.clearAllMocks();
});

describe("Single sign-on page", () => {
  const untested = () => configured();
  const tested = () => configured({ verifiedAt: "2026-10-28T14:02:00Z" });
  const on = (overrides: Partial<ssoApi.SsoProvider> = {}) =>
    configured({
      enabled: true,
      verifiedAt: "2026-10-28T14:02:00Z",
      ...overrides,
    });

  it.each([
    ["not set up", () => empty, "Not set up"],
    ["untested", untested, "Untested"],
    ["off after a good test", tested, "Off"],
    ["on", () => on(), "On"],
  ] as const)("badges a provider that is %s", async (_, settings, label) => {
    const host = await mountPage(settings());
    expect(find(host, "sso-status")!.textContent?.trim()).toBe(label);
  });

  it("says there is no provider yet before setup", async () => {
    const host = await mountPage(empty);
    expect(
      find(host, "sso-summary")!.querySelector("h2")!.textContent?.trim(),
    ).toBe("No provider yet");
  });

  it("adds the last test sign-in to the summary once one worked", async () => {
    const before = await mountPage(untested());
    expect(find(before, "sso-summary-line")!.textContent).not.toMatch(
      /Last test sign-in/,
    );
    app?.unmount();
    const after = await mountPage(tested());
    expect(find(after, "sso-summary-line")!.textContent).toMatch(
      /Last test sign-in/,
    );
  });

  it("hides the test and on/off buttons until a provider is saved", async () => {
    const host = await mountPage(empty);
    expect(find(host, "sso-test")).toBeNull();
    expect(find(host, "sso-toggle")).toBeNull();
  });

  it.each([
    ["untested", untested, true],
    ["off after a good test", tested, false],
  ] as const)(
    "lets Turn on be pressed only after a good test (%s)",
    async (_, settings, disabled) => {
      const host = await mountPage(settings());
      expect((find(host, "sso-toggle") as HTMLButtonElement).disabled).toBe(
        disabled,
      );
    },
  );

  it.each([
    ["off", tested, "Turn on"],
    ["on", () => on(), "Turn off"],
  ] as const)(
    "labels the on/off button for a provider that is %s",
    async (_, settings, label) => {
      const host = await mountPage(settings());
      expect(find(host, "sso-toggle")!.textContent?.trim()).toBe(label);
    },
  );

  it.each([
    ["a new provider", () => empty, /checks the issuer/, "Save"],
    ["a saved provider", untested, /turns single sign-on off/, "Save changes"],
  ] as const)(
    "explains what saving does for %s",
    async (_, settings, note, label) => {
      const host = await mountPage(settings());
      expect(find(host, "sso-save-note")!.textContent).toMatch(note);
      expect(
        find(host, "sso-form")!
          .querySelector('button[type="submit"]')!
          .textContent?.trim(),
      ).toBe(label);
    },
  );

  it("shows the policy switches only while single sign-on is on", async () => {
    const off = await mountPage(tested());
    expect(find(off, "sso-options")).toBeNull();
    app?.unmount();
    const enabled = await mountPage(on());
    expect(find(enabled, "sso-options")).not.toBeNull();
  });

  it("offers to remove the provider only once one is saved", async () => {
    const none = await mountPage(empty);
    expect(find(none, "sso-remove")).toBeNull();
    app?.unmount();
    const saved = await mountPage(untested());
    expect(find(saved, "sso-remove")).not.toBeNull();
  });

  it.each([
    [1, /1 account has no password\. .* locks it out/],
    [2, /2 accounts have no password\. .* locks them out/],
  ])(
    "warns about %i accounts without a password",
    async (passwordlessAccounts, warning) => {
      const host = await mountPage(on({ passwordlessAccounts }));
      expect(
        find(host, "sso-passwordless-warning")!.textContent?.replace(
          /\s+/g,
          " ",
        ),
      ).toMatch(warning);
    },
  );

  it("shows no warning when every account has a password", async () => {
    const host = await mountPage(on());
    expect(find(host, "sso-passwordless-warning")).toBeNull();
  });

  it("locks the page behind the HTTPS notice", async () => {
    const host = await mountPage({ ...empty, publicUrlSecure: false });

    expect(find(host, "sso-blocked")).not.toBeNull();
    expect(host.querySelector("fieldset")!.disabled).toBe(true);
  });
});

describe("Single sign-on page controls", () => {
  function type(host: HTMLElement, name: string, value: string): void {
    const input = host.querySelector<HTMLInputElement>(`input[name="${name}"]`);
    if (!input) throw new Error(`no ${name} input`);
    input.value = value;
    input.dispatchEvent(new Event("input"));
  }

  function flip(host: HTMLElement, id: string): void {
    const root = find(host, id);
    const input =
      root instanceof HTMLInputElement
        ? root
        : root?.querySelector<HTMLInputElement>("input");
    if (!input) throw new Error(`no ${id} switch`);
    input.checked = !input.checked;
    input.dispatchEvent(new Event("change"));
  }

  it("shows why the settings could not load", async () => {
    vi.mocked(ssoApi.fetchSsoSettings).mockRejectedValue(
      new ApiError(500, { INTERNAL_ERROR: "Database is down." }),
    );
    const host = document.createElement("div");
    document.body.append(host);
    app = createApp({ render: () => h(SsoPage) });
    app.component("RouterLink", RouterLinkStub);
    app.mount(host);
    await settle();
    expect(host.querySelector('[role="alert"]')?.textContent?.trim()).toBe(
      "Could not load the single sign-on settings.",
    );
  });

  it("saves what is typed in every field", async () => {
    const host = await mountPage(configured());
    type(host, "issuer", "https://idp.example.com");
    type(host, "clientId", "new-client");
    type(host, "clientSecret", "s3cret");
    type(host, "displayName", "Work");
    vi.mocked(ssoApi.saveSsoProvider).mockResolvedValueOnce(configured());
    find(host, "sso-form")!.dispatchEvent(new Event("submit"));
    await settle();
    expect(ssoApi.saveSsoProvider).toHaveBeenCalledWith(
      expect.objectContaining({
        issuer: "https://idp.example.com",
        clientId: "new-client",
        clientSecret: "s3cret",
        displayName: "Work",
      }),
    );
  });

  const enabled = () =>
    configured({ enabled: true, verifiedAt: "2026-10-24T10:05:00Z" });

  it("hides the password form from its switch", async () => {
    const host = await mountPage(enabled());
    vi.mocked(ssoApi.setSsoPasswordFormHidden).mockResolvedValueOnce(
      configured({ enabled: true, verifiedAt: "x", hidePasswordForm: true }),
    );
    flip(host, "sso-hide-form");
    await settle();
    expect(ssoApi.setSsoPasswordFormHidden).toHaveBeenCalledWith(true);
  });

  async function flipRequire(): Promise<HTMLElement> {
    const host = await mountPage(enabled());
    flip(host, "sso-require");
    await settle();
    return document.body.querySelector<HTMLElement>('[role="dialog"]')!;
  }

  it("asks before requiring single sign-on from its switch", async () => {
    const dialog = await flipRequire();
    expect(dialog).not.toBeNull();
    expect(ssoApi.setSsoRequired).not.toHaveBeenCalled();
  });

  it("requires single sign-on once the dialog is confirmed", async () => {
    const dialog = await flipRequire();
    vi.mocked(ssoApi.setSsoRequired).mockResolvedValueOnce(
      configured({ enabled: true, verifiedAt: "x", requireSso: true }),
    );
    button(dialog, "Require single sign-on")!.click();
    await settle();
    expect(ssoApi.setSsoRequired).toHaveBeenCalledWith(true);
  });

  it("leaves single sign-on optional when the require dialog is cancelled", async () => {
    const dialog = await flipRequire();
    button(dialog, "Cancel")!.click();
    await settle();
    expect(document.body.querySelector('[role="dialog"]')).toBeNull();
    expect(ssoApi.setSsoRequired).not.toHaveBeenCalled();
  });

  it("starts a test sign-in from its button", async () => {
    const assign = vi.fn();
    const original = window.location;
    Object.defineProperty(window, "location", {
      value: { ...original, assign },
      configurable: true,
    });
    onTestFinished(() => {
      Object.defineProperty(window, "location", {
        value: original,
        configurable: true,
      });
    });
    const host = await mountPage(enabled());
    vi.mocked(authApi.startSsoLink).mockResolvedValueOnce("https://idp/go");
    find(host, "sso-test")!.click();
    await settle();
    expect(assign).toHaveBeenCalledWith("https://idp/go");
  });

  it("turns single sign-on off from its button", async () => {
    const host = await mountPage(enabled());
    vi.mocked(ssoApi.setSsoEnabled).mockResolvedValueOnce(configured());
    find(host, "sso-toggle")!.click();
    await settle();
    expect(ssoApi.setSsoEnabled).toHaveBeenCalledWith(false);
  });

  it("says why turning single sign-on off failed", async () => {
    const host = await mountPage(enabled());
    vi.mocked(ssoApi.setSsoEnabled).mockRejectedValueOnce(
      new ApiError(500, { INTERNAL_ERROR: "Database is down." }),
    );
    find(host, "sso-toggle")!.click();
    await settle();
    expect(host.querySelector('[role="alert"]')?.textContent?.trim()).toBe(
      "Database is down.",
    );
  });

  async function openRemoveDialog(): Promise<HTMLElement> {
    const host = await mountPage(configured({ linkedAccounts: 2 }));
    button(host, "Remove provider")!.click();
    await settle();
    return document.body.querySelector<HTMLElement>('[role="dialog"]')!;
  }

  it("says in the remove dialog when the provider could not be removed", async () => {
    const dialog = await openRemoveDialog();
    vi.mocked(ssoApi.deleteSsoProvider).mockRejectedValueOnce(new Error("x"));
    button(dialog, "Remove provider")!.click();
    await settle();
    expect(dialog.textContent).toContain(
      "Single sign-on could not be removed.",
    );
  });

  it("closes the remove dialog on Cancel without removing", async () => {
    const dialog = await openRemoveDialog();
    button(dialog, "Cancel")!.click();
    await settle();
    expect(document.body.querySelector('[role="dialog"]')).toBeNull();
    expect(ssoApi.deleteSsoProvider).not.toHaveBeenCalled();
  });
});
