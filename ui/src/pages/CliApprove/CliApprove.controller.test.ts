import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { freshPinia } from "~/tests/pinia";
import {
  DEFAULT_SESSION_DAYS,
  displayCode,
  formatCountdown,
  normalizeCode,
  useCliApproveController,
} from "./CliApprove.controller";
import * as authApi from "~/services/auth.api";
import { ApiError } from "~/services/http.client";
import { useAuthStore } from "~/stores/auth.store";
import { useReauthentication } from "~/composable/reauthentication";
import { mountController } from "~/tests/mount-controller";
import { browserSessionInfo } from "~/tests/browser-session";

const { query, routerReplace, routerPush } = vi.hoisted(() => ({
  query: { value: {} as Record<string, string> },
  routerReplace: vi.fn(),
  routerPush: vi.fn(),
}));

vi.mock("vue-router", () => ({
  useRoute: () => ({ query: query.value }),
  useRouter: () => ({ replace: routerReplace, push: routerPush }),
}));

vi.mock("~/services/auth.api");

const pending: authApi.CliLoginRequest = {
  hostname: "dev-box",
  ipAddress: "203.0.113.7",
  createdAt: "2026-10-24T10:00:00Z",
  expiresAt: "2026-10-24T10:10:00Z",
  purpose: "login",
};

function settle(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve));
}

beforeEach(() => {
  freshPinia();
  vi.clearAllMocks();
  query.value = {};
  // Signed in already, in another tab, before the CLI asked.
  vi.mocked(authApi.fetchSession).mockResolvedValue({
    ...browserSessionInfo(),
    email: "dev@dopbase.com",
    role: "admin",
    csrfToken: "csrf_tab",
  });
});

afterEach(() => {
  vi.useRealTimers();
});

/** Approve a looked-up request with fake timers running. */
async function approveWithClock() {
  query.value = { code: "WDJB-MJHT" };
  vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
  vi.mocked(authApi.approveCliLogin).mockResolvedValueOnce();
  const mounted = mountController(useCliApproveController);
  await settle();
  vi.useFakeTimers();
  const close = vi.spyOn(window, "close").mockImplementation(() => {});
  onTestFinished(() => close.mockRestore());
  await mounted.controller.approve();
  return { ...mounted, close };
}

describe("code helpers", () => {
  it.each([
    ["wdjb-mjht", "WDJBMJHT"],
    [" WDJB MJHT ", "WDJBMJHT"],
    // Vowels and digits are not in the alphabet.
    ["AEIO-1234", ""],
    ["WDJB-MJHT-X", "WDJBMJHT"],
    [undefined, ""],
  ])("reads %j as %j", (typed, code) => {
    expect(normalizeCode(typed)).toBe(code);
  });

  it("puts a dash between the two halves of a code", () => {
    expect(displayCode("WDJBMJHT")).toBe("WDJB-MJHT");
  });
});

describe("useCliApproveController", () => {
  it("checks the session before showing anything", () => {
    query.value = { code: "wdjb-mjht" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller: c } = mountController(useCliApproveController);
    expect(c.step.value).toBe("checking");
  });

  it("uses the session this browser already has", async () => {
    query.value = { code: "wdjb-mjht" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    mountController(useCliApproveController);
    await settle();
    // The tab came from the terminal, so its CSRF token comes from here.
    expect(useAuthStore().csrfToken).toBe("csrf_tab");
    expect(authApi.logout).not.toHaveBeenCalled();
  });

  it("looks up the code from the link, however it was typed", async () => {
    query.value = { code: "wdjb-mjht" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    expect(authApi.inspectCliLogin).toHaveBeenCalledWith("WDJBMJHT");
    expect(c.step.value).toBe("review");
  });

  it("says who is signed in, with their role", async () => {
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    expect(c.account.value).toEqual({
      email: "dev@dopbase.com",
      role: "Administrator",
      initial: "D",
    });
  });

  it.each([
    ["login", false],
    ["reauth", true],
  ] as const)(
    "marks a %s request as a confirmation: %s",
    async (purpose, confirmation) => {
      query.value = { code: "WDJB-MJHT" };
      vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce({
        ...pending,
        purpose,
      });
      const { controller: c } = mountController(useCliApproveController);
      await settle();
      expect(c.isConfirmation.value).toBe(confirmation);
    },
  );

  it("asks for all 8 characters before looking a code up", async () => {
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    c.code.value = "WDJB";
    await c.lookUp();
    expect(c.codeError.value).toBe(
      "Enter all 8 characters shown in your terminal.",
    );
    expect(authApi.inspectCliLogin).not.toHaveBeenCalled();
  });

  it("says when a typed code is wrong or expired", async () => {
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    c.code.value = "BCDFGHJK";
    vi.mocked(authApi.inspectCliLogin).mockRejectedValueOnce(
      new ApiError(404, { DEVICE_CODE_INVALID: "invalid" }),
    );
    await c.lookUp();
    expect(c.step.value).toBe("enter");
    expect(c.codeError.value).toContain("wrong or has expired");
  });

  it("says to wait after too many wrong codes", async () => {
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    c.code.value = "BCDFGHJK";
    vi.mocked(authApi.inspectCliLogin).mockRejectedValueOnce(
      new ApiError(429, { RATE_LIMITED: "slow down" }),
    );
    await c.lookUp();
    expect(c.codeError.value).toContain("Too many wrong codes");
  });

  it("sends someone who isn't signed in to sign in, then back", async () => {
    query.value = { code: "WDJBMJHT" };
    vi.mocked(authApi.fetchSession).mockRejectedValueOnce(
      new ApiError(401, { AUTHENTICATION_REQUIRED: "log in" }),
    );
    const auth = useAuthStore();
    mountController(useCliApproveController);
    await settle();
    // Asked quietly, so the 401 raises no "session expired" state.
    expect(authApi.fetchSession).toHaveBeenCalledWith({
      notifyAuthEvents: false,
    });
    expect(authApi.inspectCliLogin).not.toHaveBeenCalled();
    expect(authApi.logout).not.toHaveBeenCalled();
    expect(auth.sessionExpired).toBe(false);
    expect(routerReplace).toHaveBeenCalledWith({
      name: "login",
      query: {
        redirect: "/cli/approve?code=WDJB-MJHT",
        notice: "cli-approve",
      },
    });
  });

  it("signs in again when this tab still can't write, even if sign-out fails", async () => {
    query.value = { code: "WDJBMJHT" };
    vi.mocked(authApi.inspectCliLogin).mockRejectedValueOnce(
      new ApiError(403, { AUTHORIZATION_DENIED: "csrf" }),
    );
    vi.mocked(authApi.logout).mockRejectedValueOnce(
      new ApiError(403, { AUTHORIZATION_DENIED: "csrf" }),
    );
    mountController(useCliApproveController);
    await settle();
    expect(authApi.logout).toHaveBeenCalled();
    expect(routerReplace).toHaveBeenCalledWith(
      expect.objectContaining({ name: "login" }),
    );
  });

  it("switches account by signing out and coming back to the code", async () => {
    query.value = { code: "WDJBMJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.logout).mockResolvedValueOnce();
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    await c.switchAccount();
    expect(authApi.logout).toHaveBeenCalled();
    expect(routerReplace).toHaveBeenCalledWith({
      name: "login",
      query: {
        redirect: "/cli/approve?code=WDJB-MJHT",
        notice: "cli-approve",
      },
    });
  });

  it("asks to confirm when the session is older, then approves", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.approveCliLogin)
      .mockRejectedValueOnce(
        new ApiError(403, { RECENT_AUTHENTICATION_REQUIRED: "confirm" }),
      )
      .mockResolvedValueOnce();
    vi.mocked(authApi.reauthenticate).mockResolvedValueOnce();
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    const reauth = useReauthentication();
    const approving = c.approve();
    await settle();
    expect(reauth.isOpen.value).toBe(true);
    expect(reauth.reason.value).toContain("90 days");
    expect(authApi.logout).not.toHaveBeenCalled();

    await reauth.submit("correct-horse-123");
    await approving;
    expect(authApi.approveCliLogin).toHaveBeenCalledTimes(2);
    expect(c.step.value).toBe("approved");
  });

  it("sends people to sign in when the session ends on the page", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.approveCliLogin).mockRejectedValueOnce(
      new ApiError(401, { AUTHENTICATION_REQUIRED: "sign in" }),
    );
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    const auth = useAuthStore();
    expect(auth.isAuthenticated).toBe(true);
    await c.approve();
    // Forgotten here as well, so the login page doesn't bounce to the
    // dashboard and its "session expired" dialog.
    expect(auth.isAuthenticated).toBe(false);
    expect(auth.sessionExpired).toBe(false);
    expect(authApi.logout).not.toHaveBeenCalled();
    expect(routerReplace).toHaveBeenCalledWith(
      expect.objectContaining({ name: "login" }),
    );
  });

  it("keeps the request when the confirm dialog is closed", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.approveCliLogin).mockRejectedValueOnce(
      new ApiError(403, { RECENT_AUTHENTICATION_REQUIRED: "confirm" }),
    );
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    const reauth = useReauthentication();
    const approving = c.approve();
    await settle();
    reauth.dismiss();
    await approving;
    expect(c.step.value).toBe("review");
    expect(c.formError.value).toBeNull();
    expect(c.deciding.value).toBeNull();
  });

  it("approves the reviewed request", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.approveCliLogin).mockResolvedValueOnce();
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    await c.approve();
    expect(authApi.approveCliLogin).toHaveBeenCalledWith("WDJBMJHT");
    expect(c.step.value).toBe("approved");
    expect(c.deciding.value).toBeNull();
  });

  it("denies the reviewed request and keeps the tab open", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.denyCliLogin).mockResolvedValueOnce();
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    await c.deny();
    expect(authApi.denyCliLogin).toHaveBeenCalledWith("WDJBMJHT");
    expect(c.step.value).toBe("denied");
    expect(c.closingIn.value).toBeNull();
  });

  it("closes the tab on request without deciding anything", async () => {
    const close = vi.spyOn(window, "close").mockImplementation(() => {});
    onTestFinished(() => close.mockRestore());
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    c.closeTab();
    expect(close).toHaveBeenCalledOnce();
    expect(authApi.denyCliLogin).not.toHaveBeenCalled();
    expect(authApi.logout).not.toHaveBeenCalled();
  });

  it("forgets a tab the browser kept open once a code is looked up", async () => {
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    vi.useFakeTimers();
    const close = vi.spyOn(window, "close").mockImplementation(() => {});
    onTestFinished(() => close.mockRestore());
    c.closeTab();
    vi.advanceTimersByTime(300);
    expect(c.closeBlocked.value).toBe(true);

    c.code.value = "WDJBMJHT";
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    await c.lookUp();

    expect(c.closeBlocked.value).toBe(false);
  });

  it("keeps the review open when the code expired meanwhile", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.approveCliLogin).mockRejectedValueOnce(
      new ApiError(404, { DEVICE_CODE_INVALID: "expired" }),
    );
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    await c.approve();
    expect(c.step.value).toBe("review");
    expect(c.formError.value).toContain("wrong or has expired");
  });

  it("counts down after approving, then closes the tab", async () => {
    const { controller: c, close } = await approveWithClock();
    expect(c.closingIn.value).toBe(5);
    vi.advanceTimersByTime(4000);
    expect(c.closingIn.value).toBe(1);
    expect(close).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1000);
    expect(close).toHaveBeenCalledOnce();
    expect(c.closingIn.value).toBeNull();
    expect(c.closeBlocked.value).toBe(false);

    // Still here, as when the browser refuses to close a tab it opened.
    vi.advanceTimersByTime(300);
    expect(c.closeBlocked.value).toBe(true);
  });

  it("keeps the tab open when asked", async () => {
    const { controller: c, close } = await approveWithClock();
    c.keepOpen();
    expect(c.closingIn.value).toBeNull();
    vi.advanceTimersByTime(10_000);
    expect(close).not.toHaveBeenCalled();
    expect(c.closeBlocked.value).toBe(false);
  });

  it("stops the countdown when starting over", async () => {
    const { controller: c, close } = await approveWithClock();
    c.startOver();
    vi.advanceTimersByTime(10_000);
    expect(close).not.toHaveBeenCalled();
  });

  it("stops the countdown when the page is left", async () => {
    const { unmount, close } = await approveWithClock();
    unmount();
    vi.advanceTimersByTime(10_000);
    expect(close).not.toHaveBeenCalled();
  });

  it("names the machine after the request's host name", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller } = mountController(useCliApproveController);
    await settle();
    expect(controller.machine.value).toBe("dev-box");
  });

  it("assumes the usual session length when an older server doesn't say", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller } = mountController(useCliApproveController);
    await settle();
    expect(controller.sessionDays.value).toBe(DEFAULT_SESSION_DAYS);
  });

  it("defaults reauthIntervalMinutes to 10 when the server omits it", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller } = mountController(useCliApproveController);
    await settle();
    expect(controller.reauthIntervalMinutes.value).toBe(10);
  });

  it("uses reauthIntervalMinutes from the inspected request", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce({
      ...pending,
      purpose: "reauth",
      reauthIntervalMinutes: 120,
    });
    const { controller } = mountController(useCliApproveController);
    await settle();
    expect(controller.reauthIntervalMinutes.value).toBe(120);
  });

  it("counts down to expiry and stops offering approval at zero", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    vi.setSystemTime(new Date("2026-10-24T10:09:57Z"));
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller } = mountController(useCliApproveController);
    await vi.waitFor(() => expect(controller.step.value).toBe("review"));
    expect(controller.expiresIn.value).toBe("0:03");
    vi.advanceTimersByTime(3000);
    expect(controller.step.value).toBe("expired");
    expect(controller.secondsLeft.value).toBe(0);
  });

  it("counts the request's lifetime when this clock disagrees with the server", async () => {
    // The fixture's deadline is long past by this machine's clock, yet the
    // server just said the request is pending.
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    vi.setSystemTime(new Date("2026-11-30T00:00:00Z"));
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller } = mountController(useCliApproveController);
    await vi.waitFor(() => expect(controller.step.value).toBe("review"));
    expect(controller.expiresIn.value).toBe("10:00");
  });

  it("starting over clears the code, the request and the countdown", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller } = mountController(useCliApproveController);
    await settle();
    expect(controller.secondsLeft.value).not.toBeNull();
    controller.startOver();
    expect(controller.secondsLeft.value).toBeNull();
    expect(controller.step.value).toBe("enter");
    expect(controller.code.value).toBe("");
    expect(controller.request.value).toBeNull();
  });
});

describe("formatCountdown", () => {
  it("shows minutes and two-digit seconds, never below zero", () => {
    expect(formatCountdown(272)).toBe("4:32");
    expect(formatCountdown(5)).toBe("0:05");
    expect(formatCountdown(-3)).toBe("0:00");
  });
});

describe("useCliApproveController failure paths", () => {
  it("says the server can't be reached when the session check fails oddly", async () => {
    vi.mocked(authApi.fetchSession).mockRejectedValueOnce(new Error("offline"));
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    expect(c.step.value).toBe("enter");
    expect(c.codeError.value).toContain("Could not reach the server");
  });

  it.each([
    ["a network error", new Error("x")],
    ["an unknown server error", new ApiError(500, { INTERNAL_ERROR: "broke" })],
  ])(
    "falls back to a plain message when a look-up fails with %s",
    async (_, failure) => {
      const { controller: c } = mountController(useCliApproveController);
      await settle();
      c.code.value = "BCDFGHJK";
      vi.mocked(authApi.inspectCliLogin).mockRejectedValueOnce(failure);
      await c.lookUp();
      expect(c.codeError.value).toBe("Could not look up this code.");
    },
  );

  it("shows no countdown when the request's dates can't be read", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce({
      ...pending,
      createdAt: "not a date",
    });
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    expect(c.step.value).toBe("review");
    expect(c.expiresIn.value).toBe("");
  });

  it("falls back to a plain message when a denial fails", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    vi.mocked(authApi.denyCliLogin).mockRejectedValueOnce(new Error("x"));
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    await c.deny();
    expect(c.formError.value).toBe("Could not deny it.");
  });

  it("expires a request that sits on screen past its lifetime", async () => {
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    vi.useFakeTimers();
    c.code.value = "BCDFGHJK";
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce({
      ...pending,
      purpose: "reauth",
    });
    await c.lookUp();
    expect(c.step.value).toBe("review");
    expect(c.isConfirmation.value).toBe(true);
    await vi.advanceTimersByTimeAsync(10 * 60 * 1000 + 1000);
    expect(c.step.value).toBe("expired");
    expect(c.secondsLeft.value).toBe(0);
  });
});

describe("useCliApproveController edges", () => {
  it("names no machine or account while signed out", async () => {
    vi.mocked(authApi.fetchSession).mockRejectedValueOnce(
      new ApiError(401, { AUTHENTICATION_REQUIRED: "sign in" }),
    );
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    expect(c.account.value).toBeNull();
    expect(c.machine.value).toBeNull();
  });

  it("leaves the code screen alone when an older request runs out", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    vi.setSystemTime(new Date("2026-10-24T10:09:57Z"));
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce(pending);
    const { controller: c } = mountController(useCliApproveController);
    await vi.waitFor(() => expect(c.step.value).toBe("review"));
    vi.mocked(authApi.inspectCliLogin).mockRejectedValueOnce(new Error("x"));
    await c.lookUp();
    vi.advanceTimersByTime(3000);
    expect(c.step.value).toBe("enter");
  });

  it("asks to confirm before a terminal can show secrets", async () => {
    query.value = { code: "WDJB-MJHT" };
    vi.mocked(authApi.inspectCliLogin).mockResolvedValueOnce({
      ...pending,
      purpose: "reauth",
    });
    vi.mocked(authApi.approveCliLogin).mockRejectedValueOnce(
      new ApiError(403, { RECENT_AUTHENTICATION_REQUIRED: "confirm" }),
    );
    const { controller: c } = mountController(useCliApproveController);
    await settle();
    const reauth = useReauthentication();
    const approving = c.approve();
    await settle();
    expect(reauth.reason.value).toContain("show secrets");
    reauth.dismiss();
    await approving;
  });
});
