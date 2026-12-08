/* eslint-disable vue/one-component-per-file */
import { createApp, defineComponent, h, nextTick } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CliApproveStep } from "./CliApprove.controller";
import * as authApi from "~/services/auth.api";
import { installQueryLayer } from "~/tests/pinia";
import { browserSessionInfo } from "~/tests/browser-session";

const { controller, state } = await vi.hoisted(async () => {
  const { ref } = await import("vue");
  return {
    // Off: the page renders the fake below. On: the real controller runs.
    state: { real: false, query: {} as Record<string, string> },
    controller: {
      step: ref<CliApproveStep>("enter"),
      code: ref(""),
      request: ref<{
        hostname: string | null;
        client: string | null;
        ipAddress: string | null;
        createdAt: string;
      } | null>(null),
      account: ref<{ email: string } | null>(null),
      isConfirmation: ref(false),
      machine: ref<string | null>(null),
      sessionDays: ref(90),
      reauthIntervalMinutes: ref(60),
      expiresIn: ref<string | null>(null),
      codeError: ref<string | null>(null),
      formError: ref<string | null>(null),
      looking: ref(false),
      deciding: ref<"approve" | "deny" | null>(null),
      closingIn: ref<number | null>(null),
      closeBlocked: ref(false),
      keepOpen: vi.fn(),
      lookUp: vi.fn(),
      approve: vi.fn(),
      deny: vi.fn(),
      switchAccount: vi.fn(),
      startOver: vi.fn(),
      closeTab: vi.fn(),
    },
  };
});

vi.mock("./CliApprove.controller", async (importOriginal) => {
  const real = await importOriginal<typeof import("./CliApprove.controller")>();
  return {
    ...real,
    useCliApproveController: () =>
      state.real ? real.useCliApproveController() : controller,
  };
});
vi.mock("vue-router", () => ({
  useRoute: () => ({ query: state.query }),
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}));
vi.mock("~/services/auth.api");
vi.mock("~/components/app/ReauthModal.vue", () => ({
  default: defineComponent({ render: () => null }),
}));

import CliApprovePage from "./CliApprove.page.vue";

let app: ReturnType<typeof createApp> | null = null;

function mount(): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({ render: () => h(CliApprovePage) });
  installQueryLayer(app);
  app.mount(host);
  return host;
}

const byId = (host: HTMLElement, id: string) =>
  host.querySelector<HTMLElement>(`[data-testid="${id}"]`);

const REQUEST = {
  hostname: "build-box",
  client: "dopbase 0.2.1",
  ipAddress: "10.0.0.7",
  createdAt: new Date().toISOString(),
};

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = "";
  controller.step.value = "enter";
  controller.code.value = "";
  controller.request.value = null;
  controller.account.value = null;
  controller.isConfirmation.value = false;
  controller.machine.value = null;
  controller.expiresIn.value = null;
  controller.formError.value = null;
  controller.closingIn.value = null;
  controller.closeBlocked.value = false;
  vi.clearAllMocks();
});

describe("CLI approval page", () => {
  it("shows a placeholder in the terminal until the whole code is typed", () => {
    controller.code.value = "BCDF";
    const host = mount();
    expect(byId(host, "cli-terminal")?.textContent).toContain("XXXX-XXXX");
  });

  it("names the signed-in account on the code form", () => {
    controller.account.value = { email: "root@dopbase.com" };
    const host = mount();
    expect(byId(host, "cli-code-form")?.textContent).toContain(
      "root@dopbase.com",
    );
  });

  it("closes the tab from the code form", () => {
    const host = mount();
    byId(host, "cli-close-tab")!.click();
    expect(controller.closeTab).toHaveBeenCalledTimes(1);
  });

  it("prints the typed code with its dash in the terminal", async () => {
    controller.code.value = "BCDFGHJK";
    const host = mount();
    await nextTick();
    expect(byId(host, "cli-terminal")?.textContent).toContain("BCDF-GHJK");
  });

  describe("reviewing a request", () => {
    beforeEach(() => {
      controller.step.value = "review";
      controller.code.value = "BCDFGHJK";
      controller.request.value = REQUEST;
      controller.account.value = { email: "root@dopbase.com" };
    });

    it("says when the request expires", () => {
      controller.expiresIn.value = "4:32";
      const host = mount();
      expect(byId(host, "cli-review")?.textContent).toContain(
        "Expires in 4:32",
      );
    });

    it("names the machine on the approve button", () => {
      controller.machine.value = "build-box";
      const host = mount();
      expect(byId(host, "cli-approve")?.textContent?.trim()).toBe(
        "Approve build-box",
      );
    });

    it("says plain Approve when the CLI didn't name its machine", () => {
      const host = mount();
      expect(byId(host, "cli-approve")?.textContent?.trim()).toBe("Approve");
    });

    it("asks to allow a confirmation request", () => {
      controller.machine.value = "build-box";
      controller.isConfirmation.value = true;
      const host = mount();
      expect(byId(host, "cli-approve")?.textContent?.trim()).toBe("Allow");
    });

    it("approves from the review", () => {
      const host = mount();
      byId(host, "cli-approve")!.click();
      expect(controller.approve).toHaveBeenCalledTimes(1);
      expect(controller.deny).not.toHaveBeenCalled();
    });

    it("denies from the review", () => {
      const host = mount();
      byId(host, "cli-deny")!.click();
      expect(controller.deny).toHaveBeenCalledTimes(1);
      expect(controller.approve).not.toHaveBeenCalled();
    });

    it("denies a code that doesn't match", () => {
      const host = mount();
      byId(host, "cli-mismatch")!.click();
      expect(controller.deny).toHaveBeenCalledTimes(1);
    });

    it("switches account from the review", () => {
      const host = mount();
      byId(host, "cli-switch-account")!.click();
      expect(controller.switchAccount).toHaveBeenCalledTimes(1);
    });

    it("shows why a decision failed", () => {
      controller.formError.value = "The request is gone.";
      const host = mount();
      expect(byId(host, "cli-review")?.textContent).toContain(
        "The request is gone.",
      );
    });

    it("leaves out the account line when no one is signed in", () => {
      controller.account.value = null;
      const host = mount();
      expect(byId(host, "cli-review")).not.toBeNull();
      expect(byId(host, "cli-account")).toBeNull();
    });

    it.each([
      ["hostname", 0],
      ["client", 1],
      ["ipAddress", 2],
    ] as const)(
      "says Not reported when the CLI didn't send its %s",
      (field, row) => {
        controller.request.value = { ...REQUEST, [field]: null };
        const host = mount();
        const details = host.querySelectorAll("[data-testid='cli-review'] dd");
        expect(details[row]?.textContent?.trim()).toBe("Not reported");
      },
    );
  });

  it("says when the request expired", () => {
    controller.step.value = "expired";
    const host = mount();
    expect(byId(host, "cli-expired")).not.toBeNull();
  });

  it("confirms an approval and offers to keep the tab open", () => {
    controller.step.value = "approved";
    controller.account.value = { email: "root@dopbase.com" };
    controller.closingIn.value = 4;
    const host = mount();

    expect(byId(host, "cli-done")).not.toBeNull();
    expect(byId(host, "cli-closing")).not.toBeNull();
    byId(host, "cli-keep-open")!.click();
    expect(controller.keepOpen).toHaveBeenCalled();
  });

  it("says a denial went through", () => {
    controller.step.value = "denied";
    const host = mount();
    expect(byId(host, "cli-denied-icon")).not.toBeNull();
  });

  it("shows a spinner while it checks the session", () => {
    controller.step.value = "checking";
    const host = mount();
    expect(byId(host, "cli-checking")).not.toBeNull();
  });

  it("takes the code typed into the boxes", async () => {
    const host = mount();
    const boxes = [...host.querySelectorAll<HTMLInputElement>("input")];
    boxes[0]!.value = "BCDFGHJK";
    boxes[0]!.dispatchEvent(new Event("input"));
    await nextTick();
    expect(controller.code.value).toBe("BCDFGHJK");
  });

  it("looks the code up when the form is submitted", () => {
    const host = mount();
    byId(host, "cli-code-form")!.dispatchEvent(
      new Event("submit", { cancelable: true }),
    );
    expect(controller.lookUp).toHaveBeenCalledTimes(1);
  });

  it("lets the person switch account from the code form", () => {
    controller.account.value = { email: "root@dopbase.com" };
    const host = mount();
    const form = byId(host, "cli-code-form")!;
    [...form.querySelectorAll<HTMLButtonElement>("button")]
      .find((button) => button.textContent?.trim() === "Switch account")!
      .click();
    expect(controller.switchAccount).toHaveBeenCalledTimes(1);
  });

  it("says it's checking the code once all of it is typed", () => {
    controller.step.value = "checking";
    controller.code.value = "BCDFGHJK";
    const host = mount();
    expect(byId(host, "cli-checking")?.textContent).toContain(
      "Checking the code",
    );
  });

  it("counts down one second in the singular", () => {
    controller.step.value = "approved";
    controller.account.value = { email: "root@dopbase.com" };
    controller.closingIn.value = 1;
    const host = mount();
    expect(byId(host, "cli-closing")?.textContent).toContain("1 second.");
  });

  it("says when the tab couldn't close itself", () => {
    controller.step.value = "approved";
    controller.account.value = { email: "root@dopbase.com" };
    controller.closeBlocked.value = true;
    const host = mount();
    expect(byId(host, "cli-close-note")?.textContent?.trim()).toBe(
      "Your browser kept this tab open. You can close it now.",
    );
  });

  it.each(["enter", "expired", "denied"] as const)(
    "says the tab stayed open on the %s step when Close tab can't close it",
    (step) => {
      controller.step.value = step;
      const host = mount();
      expect(byId(host, "cli-close-note")).toBeNull();
      app?.unmount();
      document.body.innerHTML = "";
      controller.closeBlocked.value = true;
      const blocked = mount();
      expect(byId(blocked, "cli-close-note")?.getAttribute("role")).toBe(
        "status",
      );
    },
  );

  it("confirms access for a confirmation request and says the tab can close", () => {
    controller.step.value = "approved";
    controller.isConfirmation.value = true;
    const host = mount();
    expect(host.textContent).toContain("Access confirmed");
    expect(byId(host, "cli-close-note")?.textContent).toContain(
      "You can close this tab.",
    );
  });
});

describe("CLI approval page with the real controller", () => {
  const pending: authApi.CliLoginRequest = {
    hostname: "build-box",
    ipAddress: "10.0.0.7",
    createdAt: new Date().toISOString(),
    expiresAt: new Date(Date.now() + 10 * 60_000).toISOString(),
    purpose: "login",
  };

  beforeEach(() => {
    state.real = true;
    vi.mocked(authApi.fetchSession).mockResolvedValue({
      ...browserSessionInfo(),
      email: "root@dopbase.com",
      role: "admin",
      csrfToken: "csrf_tab",
    });
  });

  afterEach(() => {
    state.real = false;
    state.query = {};
  });

  it("looks up the code typed into the boxes", async () => {
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const host = mount();
    await vi.waitFor(() => expect(byId(host, "cli-code-form")).not.toBeNull());
    const box = host.querySelector<HTMLInputElement>("input")!;
    box.value = "bcdf-ghjk";
    box.dispatchEvent(new Event("input"));
    await vi.waitFor(() => expect(byId(host, "cli-review")).not.toBeNull());
    expect(authApi.inspectCliLogin).toHaveBeenCalledWith("BCDFGHJK");
  });

  it("signs in the terminal the link named once approved", async () => {
    state.query = { code: "BCDF-GHJK" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.approveCliLogin).mockResolvedValueOnce();
    const host = mount();
    await vi.waitFor(() => expect(byId(host, "cli-review")).not.toBeNull());
    byId(host, "cli-approve")!.click();
    await vi.waitFor(() => expect(byId(host, "cli-done")).not.toBeNull());
    expect(authApi.approveCliLogin).toHaveBeenCalledWith("BCDFGHJK");
    expect(
      byId(host, "cli-done")?.querySelector("h1")?.textContent?.trim(),
    ).toBe("build-box is signed in");
  });

  it("omits the minute duration on confirmation when recent authentication is disabled", async () => {
    state.query = { code: "BCDF-GHJK" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce({
      ...pending,
      purpose: "reauth",
      reauthIntervalMinutes: 0,
    });
    const host = mount();
    await vi.waitFor(() => expect(byId(host, "cli-review")).not.toBeNull());
    const accountText = byId(host, "cli-account")?.textContent ?? "";
    expect(accountText.replace(/\s+/g, " ")).toContain(
      "Lets the terminal signed in as root@dopbase.com show secret values.",
    );
  });
});
