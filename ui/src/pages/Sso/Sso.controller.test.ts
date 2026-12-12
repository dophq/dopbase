import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { forgetQueries, freshPinia } from "~/tests/pinia";
import { useSsoController } from "./Sso.controller";
import * as ssoApi from "~/services/sso.api";
import * as authApi from "~/services/auth.api";
import { ApiError } from "~/services/http.client";
import { mountController } from "~/tests/mount-controller";

const { query, routerReplace } = vi.hoisted(() => ({
  query: { value: {} as Record<string, string> },
  routerReplace: vi.fn(),
}));

vi.mock("vue-router", () => ({
  useRoute: () => ({ query: query.value }),
  useRouter: () => ({ replace: routerReplace }),
}));

vi.mock("~/services/sso.api");
vi.mock("~/services/auth.api");

function preset(
  id: string,
  buttonLabel: string,
  issuer: string,
  hint = `Set up ${buttonLabel}.`,
): ssoApi.SsoPreset {
  return { id, label: buttonLabel, buttonLabel, issuer, hint };
}

const empty: ssoApi.SsoSettings = {
  provider: null,
  redirectUri: "https://example.dopbase.dev/api/v1/auth/sso/callback",
  publicUrl: "https://example.dopbase.dev",
  publicUrlSecure: true,
  presets: [
    preset("google", "Google", "https://accounts.google.com"),
    preset("auth0", "Auth0", "https://<tenant>.<region>.auth0.com/"),
    preset("generic", "SSO", "https://idp.example.com", "Use the issuer."),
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

function settle(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve));
}

/** Opens the page as if in a new tab, so it reads `settings` from the server. */
async function mounted(settings: ssoApi.SsoSettings) {
  forgetQueries();
  vi.mocked(ssoApi.fetchSsoSettings).mockResolvedValueOnce(settings);
  const { controller } = mountController(useSsoController);
  await settle();
  return controller;
}

type Controller = Awaited<ReturnType<typeof mounted>>;

/** Replaces `window.location` with one whose `assign` is a spy, for this test. */
function stubLocationAssign() {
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
  return assign;
}

const ready = () => configured({ enabled: true, verifiedAt: "x" });
const apiFail = (message: string) =>
  new ApiError(500, { INTERNAL_ERROR: message });
const abort = () => new DOMException("stop", "AbortError");

beforeEach(() => {
  freshPinia();
  vi.clearAllMocks();
  query.value = {};
});

describe("useSsoController", () => {
  it("says nothing is set up when the server has no provider", async () => {
    const c = await mounted(empty);
    expect(c.status.value).toBe("none");
  });

  it("asks for the issuer, client ID and secret before saving a new provider", async () => {
    const c = await mounted(empty);
    c.choosePreset("google");
    await c.save();
    expect(c.fieldErrors.value).toEqual({
      issuer: "Enter the issuer URL.",
      clientId: "Enter the client ID.",
      clientSecret: "Enter the client secret.",
    });
    expect(ssoApi.saveSsoProvider).not.toHaveBeenCalled();
  });

  describe("saving a new provider", () => {
    async function savedNew(): Promise<Controller> {
      const c = await mounted(empty);
      c.choosePreset("google");
      c.issuer.value = " https://accounts.google.com ";
      c.clientId.value = "client";
      c.clientSecret.value = "secret";
      vi.mocked(ssoApi.saveSsoProvider).mockResolvedValueOnce(configured());
      await c.save();
      return c;
    }

    it("sends the trimmed form with the secret", async () => {
      await savedNew();
      expect(ssoApi.saveSsoProvider).toHaveBeenCalledWith({
        preset: "google",
        displayName: "Google",
        issuer: "https://accounts.google.com",
        clientId: "client",
        clientSecret: "secret",
      });
    });

    it("empties the secret field once saved", async () => {
      const c = await savedNew();
      expect(c.clientSecret.value).toBe("");
    });

    it("asks for a test sign-in next", async () => {
      const c = await savedNew();
      expect(c.status.value).toBe("unverified");
      expect(c.notice.value).toBe("Settings saved. Run a test sign-in next.");
    });
  });

  it("keeps the stored secret when the field is left blank", async () => {
    const c = await mounted(configured({ verifiedAt: "2026-10-24T10:05:00Z" }));
    expect(c.status.value).toBe("ready");
    c.displayName.value = "Google Workspace";
    vi.mocked(ssoApi.saveSsoProvider).mockResolvedValueOnce(
      configured({ displayName: "Google Workspace", verifiedAt: "x" }),
    );
    await c.save();
    expect(ssoApi.saveSsoProvider).toHaveBeenCalledWith(
      expect.not.objectContaining({ clientSecret: expect.anything() }),
    );
  });

  it("asks for a button label when it is blank", async () => {
    const c = await mounted(ready());
    c.displayName.value = " ";
    await c.save();
    expect(c.fieldErrors.value.displayName).toBe(
      "Enter the label for the sign-in button.",
    );
    expect(ssoApi.saveSsoProvider).not.toHaveBeenCalled();
  });

  it("says plainly that a tested provider saved", async () => {
    const c = await mounted(ready());
    vi.mocked(ssoApi.saveSsoProvider).mockResolvedValueOnce(ready());
    await c.save();
    expect(c.notice.value).toBe("Settings saved.");
  });

  it.each([
    [
      "a bad name",
      new ApiError(422, { SSO_NAME_INVALID: "Bad name." }),
      "displayName",
      "Bad name.",
    ],
    [
      "a bad issuer",
      new ApiError(422, { SSO_ISSUER_INVALID: "Bad issuer." }),
      "issuer",
      "Bad issuer.",
    ],
    [
      "a missing discovery document",
      new ApiError(422, { SSO_DISCOVERY_FAILED: "No discovery document." }),
      "issuer",
      "No discovery document.",
    ],
    [
      "an unknown client",
      new ApiError(422, { SSO_CLIENT_INVALID: "Unknown client." }),
      "clientId",
      "Unknown client.",
    ],
    [
      "a client error about the secret",
      new ApiError(422, {
        SSO_CLIENT_INVALID: "The client secret is too long.",
      }),
      "clientSecret",
      "The client secret is too long.",
    ],
    ["another server error", apiFail("Server broke."), "page", "Server broke."],
    [
      "a network failure",
      new Error("x"),
      "page",
      "The settings could not be saved.",
    ],
  ] as const)(
    "puts %s where the form shows it",
    async (_, error, where, message) => {
      const c = await mounted(configured());
      vi.mocked(ssoApi.saveSsoProvider).mockRejectedValueOnce(error);
      await c.save();
      const shown =
        where === "page" ? c.actionError.value : c.fieldErrors.value[where];
      expect(shown).toBe(message);
    },
  );

  it("says the test sign-in worked when the callback comes back linked", async () => {
    query.value = { linked: "1" };
    const c = await mounted(configured({ verifiedAt: "2026-10-24T10:05:00Z" }));
    expect(c.notice.value).toBe(
      "Test sign-in worked. You can turn on single sign-on now.",
    );
  });

  it("explains a failed test sign-in from the callback", async () => {
    query.value = { sso_error: "cancelled" };
    const c = await mounted(configured());
    expect(c.actionError.value).toMatch(/cancelled/);
  });

  it.each([[{ linked: "1" }], [{ sso_error: "cancelled" }]])(
    "drops the callback query %o once read",
    async (callback) => {
      query.value = callback;
      await mounted(configured());
      expect(routerReplace).toHaveBeenCalledWith({ query: {} });
    },
  );

  it("removes the provider after confirmation", async () => {
    const c = await mounted(configured({ linkedAccounts: 3 }));
    c.promptRemove();
    expect(c.confirmingRemove.value).toBe(true);
    vi.mocked(ssoApi.deleteSsoProvider).mockResolvedValueOnce();
    vi.mocked(ssoApi.fetchSsoSettings).mockResolvedValueOnce(empty);
    await c.confirmRemove();
    expect(c.confirmingRemove.value).toBe(false);
    expect(c.status.value).toBe("none");
    expect(c.notice.value).toBe("Single sign-on was removed.");
  });

  it("closes the remove dialog when asked", async () => {
    const c = await mounted(configured());
    c.promptRemove();
    c.closeRemove();
    expect(c.confirmingRemove.value).toBe(false);
  });

  it("turns single sign-on on when it is off", async () => {
    const c = await mounted(configured({ verifiedAt: "x" }));
    vi.mocked(ssoApi.setSsoEnabled).mockResolvedValueOnce(ready());
    await c.toggle();
    expect(ssoApi.setSsoEnabled).toHaveBeenCalledWith(true);
    expect(c.status.value).toBe("enabled");
  });

  it("says everyone signs in with a password once it is off", async () => {
    const c = await mounted(ready());
    vi.mocked(ssoApi.setSsoEnabled).mockResolvedValueOnce(
      configured({ verifiedAt: "x" }),
    );
    await c.toggle();
    expect(ssoApi.setSsoEnabled).toHaveBeenCalledWith(false);
    expect(c.notice.value).toMatch(/is off/);
  });

  it("asks before requiring single sign-on", async () => {
    const c = await mounted(ready());
    c.changeRequired(true);
    expect(c.confirmingRequire.value).toBe(true);
    expect(ssoApi.setSsoRequired).not.toHaveBeenCalled();
  });

  it("requires single sign-on once confirmed and says who was signed out", async () => {
    const c = await mounted(ready());
    c.changeRequired(true);
    vi.mocked(ssoApi.setSsoRequired).mockResolvedValueOnce(
      configured({ enabled: true, verifiedAt: "x", requireSso: true }),
    );
    await c.toggleRequired();
    expect(ssoApi.setSsoRequired).toHaveBeenCalledWith(true);
    expect(c.confirmingRequire.value).toBe(false);
    expect(c.provider.value?.requireSso).toBe(true);
    expect(c.notice.value).toMatch(/signed out/);
  });

  it("lifts the requirement without asking", async () => {
    const c = await mounted(
      configured({ enabled: true, verifiedAt: "x", requireSso: true }),
    );
    vi.mocked(ssoApi.setSsoRequired).mockResolvedValueOnce(ready());
    c.changeRequired(false);
    await settle();
    expect(c.confirmingRequire.value).toBe(false);
    expect(ssoApi.setSsoRequired).toHaveBeenCalledWith(false);
  });

  it("says passwords work again once the requirement is lifted", async () => {
    const c = await mounted(
      configured({ enabled: true, verifiedAt: "x", requireSso: true }),
    );
    vi.mocked(ssoApi.setSsoRequired).mockResolvedValueOnce(ready());
    await c.toggleRequired();
    expect(c.notice.value).toBe("Passwords work again for everyone.");
  });

  it("closes the require dialog when asked", async () => {
    const c = await mounted(ready());
    c.changeRequired(true);
    c.closeRequire();
    expect(c.confirmingRequire.value).toBe(false);
  });

  it("hides the password form on the sign-in page", async () => {
    const c = await mounted(ready());
    vi.mocked(ssoApi.setSsoPasswordFormHidden).mockResolvedValueOnce(
      configured({ enabled: true, verifiedAt: "x", hidePasswordForm: true }),
    );
    await c.setPasswordFormHidden(true);
    expect(ssoApi.setSsoPasswordFormHidden).toHaveBeenCalledWith(true);
    expect(c.provider.value?.hidePasswordForm).toBe(true);
    expect(c.notice.value).toMatch(/only the single sign-on button/);
  });

  it("shows the password form on the sign-in page again", async () => {
    const c = await mounted(
      configured({ enabled: true, verifiedAt: "x", hidePasswordForm: true }),
    );
    vi.mocked(ssoApi.setSsoPasswordFormHidden).mockResolvedValueOnce(ready());
    await c.setPasswordFormHidden(false);
    expect(ssoApi.setSsoPasswordFormHidden).toHaveBeenCalledWith(false);
    expect(c.notice.value).toMatch(/password form again/);
  });

  it("sends root to the provider for a test sign-in", async () => {
    const assign = stubLocationAssign();
    const c = await mounted(configured());
    vi.mocked(authApi.startSsoLink).mockResolvedValueOnce("https://idp/go");
    await c.testSignIn();
    expect(assign).toHaveBeenCalledWith("https://idp/go");
  });

  it("lets root try the test sign-in again when it can't start", async () => {
    const c = await mounted(configured());
    vi.mocked(authApi.startSsoLink).mockRejectedValueOnce(new Error("x"));
    await c.testSignIn();
    expect(c.testing.value).toBe(false);
  });

  it("locks setup while the public URL is not HTTPS", async () => {
    const c = await mounted({
      ...empty,
      publicUrl: "http://dopbase.internal",
      publicUrlSecure: false,
    });
    expect(c.blocked.value).toBe(true);
    const secure = await mounted(empty);
    expect(secure.blocked.value).toBe(false);
  });

  it("lists the presets the server sends, in its order", async () => {
    const c = await mounted({
      ...empty,
      presets: [
        ...empty.presets,
        preset("pocket-id", "Pocket ID", "https://id.example.com"),
      ],
    });
    expect(c.presetOptions.value.map((option) => option.value)).toEqual([
      "google",
      "auth0",
      "generic",
      "pocket-id",
    ]);
  });

  it("fills the label, issuer example and hint from the chosen preset", async () => {
    const c = await mounted({
      ...empty,
      presets: [
        ...empty.presets,
        preset(
          "pocket-id",
          "Pocket ID",
          "https://id.example.com",
          "Add a client.",
        ),
      ],
    });
    c.choosePreset("pocket-id");
    expect(c.displayName.value).toBe("Pocket ID");
    expect(c.presetHint.value).toBe("Add a client.");
    expect(c.issuerPlaceholder.value).toBe("https://id.example.com");
  });

  it("replaces the button label only while it is a preset default", async () => {
    const c = await mounted(empty);
    c.choosePreset("auth0");
    expect(c.displayName.value).toBe("Auth0");
    c.choosePreset("google");
    expect(c.displayName.value).toBe("Google");
    c.displayName.value = "Company login";
    c.choosePreset("auth0");
    expect(c.displayName.value).toBe("Company login");
  });

  it("treats a stored preset that is no longer listed as generic", async () => {
    const c = await mounted(configured({ preset: "retired" }));
    expect(c.preset.value).toBe("retired");
    expect(c.presetHint.value).toBe("Use the issuer.");
    expect(c.issuerPlaceholder.value).toBe("https://idp.example.com");
  });

  it("reloads the settings into the form", async () => {
    const c = await mounted(configured());
    vi.mocked(ssoApi.fetchSsoSettings).mockResolvedValueOnce(
      configured({ displayName: "Work" }),
    );
    await c.load();
    expect(c.displayName.value).toBe("Work");
  });

  it("does nothing for provider actions before a provider exists", async () => {
    const c = await mounted(empty);
    await c.toggle();
    await c.toggleRequired();
    expect(ssoApi.setSsoEnabled).not.toHaveBeenCalled();
    expect(ssoApi.setSsoRequired).not.toHaveBeenCalled();
  });

  describe("summary and danger cards", () => {
    it.each([
      [
        "untested",
        {},
        "Saved. Run a test sign-in as root before you turn it on. Nobody else sees a change yet.",
      ],
      [
        "off after a good test",
        { verifiedAt: "2026-10-24T10:05:00Z" },
        "The last test sign-in worked, so you can turn it on.",
      ],
      [
        "on with one linked person",
        {
          enabled: true,
          verifiedAt: "2026-10-24T10:05:00Z",
          linkedAccounts: 1,
        },
        "1 person has linked their account.",
      ],
      [
        "on with several linked people",
        {
          enabled: true,
          verifiedAt: "2026-10-24T10:05:00Z",
          linkedAccounts: 4,
        },
        "4 people have linked their account.",
      ],
    ] as const)(
      "says where setup stands when %s",
      async (_, overrides, line) => {
        const c = await mounted(configured(overrides));
        expect(c.providerSummary.value).toBe(line);
      },
    );

    it("names the provider by its preset, or by the button label when generic", async () => {
      const google = await mounted(configured());
      expect(google.providerName.value).toBe("Google");

      const generic = await mounted(
        configured({ preset: "generic", displayName: "Company login" }),
      );
      expect(generic.providerName.value).toBe("Company login");
    });

    it.each([
      [0, "No accounts are linked yet."],
      [1, "Unlinks 1 account."],
      [4, "Unlinks 4 accounts."],
    ])(
      "counts %i linked accounts that removing the provider unlinks",
      async (linkedAccounts, count) => {
        const c = await mounted(configured({ linkedAccounts }));
        expect(c.removeSummary.value).toBe(
          `${count} People without a password can't sign in until you set one.`,
        );
      },
    );

    it("points to the form before a provider is saved", async () => {
      const c = await mounted(empty);
      expect(c.providerName.value).toBe("");
      expect(c.providerSummary.value).toBe(
        "Fill in the provider below and save. Then run a test sign-in before you turn it on.",
      );
    });
  });
});

describe("useSsoController failures", () => {
  type Action = [
    name: string,
    fail: (error: unknown) => void,
    run: (c: Controller) => Promise<void>,
    read: (c: Controller) => string | null,
    fallback: string,
  ];
  const changed = "The setting could not be changed.";
  const actions: Action[] = [
    [
      "turning single sign-on on or off",
      (error) => vi.mocked(ssoApi.setSsoEnabled).mockRejectedValueOnce(error),
      (c) => c.toggle(),
      (c) => c.actionError.value,
      changed,
    ],
    [
      "requiring single sign-on",
      (error) => vi.mocked(ssoApi.setSsoRequired).mockRejectedValueOnce(error),
      (c) => c.toggleRequired(),
      (c) => c.actionError.value,
      changed,
    ],
    [
      "hiding the password form",
      (error) =>
        vi.mocked(ssoApi.setSsoPasswordFormHidden).mockRejectedValueOnce(error),
      (c) => c.setPasswordFormHidden(true),
      (c) => c.actionError.value,
      changed,
    ],
    [
      "removing the provider",
      (error) =>
        vi.mocked(ssoApi.deleteSsoProvider).mockRejectedValueOnce(error),
      (c) => c.confirmRemove(),
      (c) => c.removeError.value,
      "Single sign-on could not be removed.",
    ],
    [
      "starting a test sign-in",
      (error) => vi.mocked(authApi.startSsoLink).mockRejectedValueOnce(error),
      (c) => c.testSignIn(),
      (c) => c.actionError.value,
      "Could not start the test sign-in.",
    ],
  ];

  it.each(actions)(
    "passes on the server's reason when %s fails",
    async (_, fail, run, read) => {
      const c = await mounted(ready());
      fail(apiFail("Busy."));
      await run(c);
      expect(read(c)).toBe("Busy.");
    },
  );

  it.each(actions)(
    "words a plain message when %s fails without a reason",
    async (_, fail, run, read, fallback) => {
      const c = await mounted(ready());
      fail(new Error("x"));
      await run(c);
      expect(read(c)).toBe(fallback);
    },
  );

  const cancellable: Action[] = [
    [
      "a save",
      (error) => vi.mocked(ssoApi.saveSsoProvider).mockRejectedValueOnce(error),
      (c) => c.save(),
      (c) => c.actionError.value,
      "",
    ],
    ...actions.filter(([name]) => name !== "starting a test sign-in"),
  ];

  it.each(cancellable)(
    "stays quiet when %s is cancelled",
    async (_, fail, run, read) => {
      const c = await mounted(ready());
      fail(abort());
      await run(c);
      expect(read(c)).toBeNull();
    },
  );
});

describe("useSsoController edges", () => {
  it("has safe defaults while the first read is still out", async () => {
    forgetQueries();
    vi.mocked(ssoApi.fetchSsoSettings).mockReturnValueOnce(
      new Promise(() => {}),
    );
    const { controller: c } = mountController(useSsoController);
    await settle();
    expect(c.presetOptions.value).toEqual([]);
    expect(c.issuerPlaceholder.value).toBe("");
    expect(c.presetHint.value).toBe("");
    expect(c.removeSummary.value).toContain("No accounts are linked yet.");
    c.choosePreset("google");
    expect(c.displayName.value).toBe("");
  });

  it("leaves the form alone when a reload brings nothing back", async () => {
    forgetQueries();
    onTestFinished(() => {
      vi.mocked(ssoApi.fetchSsoSettings).mockReset();
    });
    vi.mocked(ssoApi.fetchSsoSettings).mockRejectedValue(new Error("down"));
    const { controller: c } = mountController(useSsoController);
    await settle();
    c.displayName.value = "Typed";
    await c.load();
    expect(c.displayName.value).toBe("Typed");
  });

  it("keeps the require dialog open while its request runs", async () => {
    const c = await mounted(ready());
    let finish!: (value: ssoApi.SsoSettings) => void;
    vi.mocked(ssoApi.setSsoRequired).mockReturnValueOnce(
      new Promise((resolve) => (finish = resolve)),
    );
    c.changeRequired(true);
    const requiring = c.toggleRequired();
    c.closeRequire();
    expect(c.confirmingRequire.value).toBe(true);
    finish(ready());
    await requiring;
  });

  it("keeps the remove dialog open while its request runs", async () => {
    const c = await mounted(ready());
    let release!: () => void;
    vi.mocked(ssoApi.deleteSsoProvider).mockReturnValueOnce(
      new Promise<void>((resolve) => (release = resolve)),
    );
    vi.mocked(ssoApi.fetchSsoSettings).mockResolvedValueOnce(empty);
    c.promptRemove();
    const removing = c.confirmRemove();
    c.closeRemove();
    expect(c.confirmingRemove.value).toBe(true);
    release();
    await removing;
  });
});
