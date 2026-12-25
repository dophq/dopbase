import { createApp, h, nextTick, ref, type VNode } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DbModal, DbSheet } from "~/components/ui";

let app: ReturnType<typeof createApp> | null = null;

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.replaceChildren();
});

function mount(render: () => VNode[]): void {
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({ render });
  app.mount(host);
}

const byId = (id: string) => document.getElementById(id)!;
const button = (id: string, props: Record<string, unknown> = {}) =>
  h("button", { id, ...props }, id);

/** The dialog takes the focus on the next frame. */
async function focusMovesIn(title: string): Promise<void> {
  await vi.waitFor(() =>
    expect(document.activeElement?.getAttribute("aria-label")).toBe(title),
  );
}

/** Presses Tab. The test browser moves nothing by itself. */
function tab(shiftKey = false): KeyboardEvent {
  const event = new KeyboardEvent("keydown", {
    key: "Tab",
    shiftKey,
    bubbles: true,
    cancelable: true,
  });
  (document.activeElement ?? document.body).dispatchEvent(event);
  return event;
}

const focused = () => document.activeElement?.id;

describe.each([
  ["DbModal", DbModal, "Close dialog"],
  ["DbSheet", DbSheet, "Close"],
])("focus in %s", (_, Dialog, closeLabel) => {
  const open = ref(false);
  const onClose = () => (open.value = false);

  async function openFromButton(controls: () => VNode[]): Promise<void> {
    open.value = false;
    mount(() => [
      button("opener"),
      button("elsewhere"),
      h(
        Dialog,
        { open: open.value, title: "Rename", onClose },
        { default: controls },
      ),
    ]);
    byId("opener").focus();
    open.value = true;
    await focusMovesIn("Rename");
  }

  const closeButton = () =>
    document.querySelector<HTMLElement>(`[aria-label="${closeLabel}"]`)!;

  it("goes from the last control to the first with Tab", async () => {
    await openFromButton(() => [button("name"), button("save")]);
    byId("save").focus();

    tab();

    expect(document.activeElement).toBe(closeButton());
  });

  it("goes from the first control to the last with Shift+Tab", async () => {
    await openFromButton(() => [button("name"), button("save")]);
    closeButton().focus();

    tab(true);

    expect(focused()).toBe("save");
  });

  it("leaves Tab between two controls to the browser", async () => {
    await openFromButton(() => [button("name"), button("save")]);
    byId("name").focus();

    expect(tab().defaultPrevented).toBe(false);
  });

  it("returns to what opened it", async () => {
    await openFromButton(() => [button("save")]);

    open.value = false;

    await vi.waitFor(() => expect(focused()).toBe("opener"));
  });

  it("stays where the owner puts it on close", async () => {
    await openFromButton(() => [button("save")]);

    open.value = false;
    byId("elsewhere").focus();
    await nextTick();
    await nextTick();

    expect(focused()).toBe("elsewhere");
  });
});

describe("focus around a dialog's edges", () => {
  function mountOpen(controls: () => VNode[]): void {
    mount(() => [
      h(
        DbModal,
        { open: true, title: "Kind", persistent: true },
        { default: controls },
      ),
    ]);
  }

  it("skips a last control that is disabled", async () => {
    mountOpen(() => [
      button("first"),
      button("last"),
      button("off", { disabled: true }),
    ]);
    await focusMovesIn("Kind");
    byId("last").focus();

    tab();

    expect(focused()).toBe("first");
  });

  it("skips a last control that is hidden", async () => {
    mountOpen(() => [
      button("first"),
      button("last"),
      button("off", { style: "display: none" }),
    ]);
    await focusMovesIn("Kind");
    byId("last").focus();

    tab();

    expect(focused()).toBe("first");
  });

  it("works in a browser without checkVisibility", async () => {
    const check = Object.getOwnPropertyDescriptor(
      Element.prototype,
      "checkVisibility",
    )!;
    Reflect.deleteProperty(Element.prototype, "checkVisibility");
    try {
      mountOpen(() => [button("first"), button("last")]);
      await focusMovesIn("Kind");
      byId("last").focus();

      tab();

      expect(focused()).toBe("first");
    } finally {
      Object.defineProperty(Element.prototype, "checkVisibility", check);
    }
  });

  it("counts a group of radio buttons once, at the picked one", async () => {
    const radio = (id: string, checked: boolean) =>
      h("input", { type: "radio", name: "kind", id, checked });
    mountOpen(() => [
      button("first"),
      radio("text", true),
      radio("file", false),
    ]);
    await focusMovesIn("Kind");
    byId("text").focus();

    tab();

    expect(focused()).toBe("first");
  });
});

describe("focus with two dialogs open", () => {
  const top = ref(false);
  const saving = ref(false);

  async function openBoth(): Promise<void> {
    top.value = false;
    saving.value = false;
    mount(() => [
      h(
        DbModal,
        { open: true, title: "Rename", persistent: true },
        { default: () => [button("save", { disabled: saving.value })] },
      ),
      h(
        DbModal,
        {
          open: top.value,
          title: "Confirm your password",
          layer: "auth",
          persistent: true,
        },
        { default: () => [button("password"), button("confirm")] },
      ),
    ]);
    await focusMovesIn("Rename");
    byId("save").focus();
    top.value = true;
    await focusMovesIn("Confirm your password");
  }

  it("brings a lost focus back to the one on top with Tab", async () => {
    await openBoth();
    (document.activeElement as HTMLElement).blur();

    tab();

    expect(focused()).toBe("password");
  });

  it("goes back into the one below", async () => {
    await openBoth();

    top.value = false;

    await vi.waitFor(() => expect(focused()).toBe("save"));
  });

  it("goes to the dialog below when its button is off", async () => {
    await openBoth();

    saving.value = true;
    top.value = false;

    await focusMovesIn("Rename");
  });
});
