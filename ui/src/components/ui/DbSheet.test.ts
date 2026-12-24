import { createApp, h, nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import DbModal from "./DbModal.vue";
import DbSheet from "./DbSheet.vue";
import { modalsSuspended } from "~/composable/modal-suspension";

let app: ReturnType<typeof createApp> | null = null;

afterEach(() => {
  app?.unmount();
  app = null;
  modalsSuspended.value = false;
  document.body.innerHTML = "";
  document.body.style.overflow = "";
});

describe("DbSheet", () => {
  it("closes on Escape but not on other keys", async () => {
    const onClose = vi.fn();
    const host = document.createElement("div");
    document.body.append(host);
    app = createApp(() =>
      h(DbSheet, { open: true, title: "Event", side: "right", onClose }),
    );
    app.mount(host);
    await nextTick();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(onClose).not.toHaveBeenCalled();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("hides and asks its owner to close once the session expires", async () => {
    const onClose = vi.fn();
    const host = document.createElement("div");
    document.body.append(host);
    app = createApp(() => [
      h(DbModal, { open: true, title: "Session expired", layer: "session" }),
      h(DbSheet, { open: true, title: "Generate a value", onClose }),
    ]);
    app.mount(host);
    await nextTick();

    modalsSuspended.value = true;

    await vi.waitFor(() =>
      expect(
        document.querySelector('[aria-label="Generate a value"]'),
      ).toBeNull(),
    );
    expect(onClose).toHaveBeenCalledOnce();
    // The dialog still holds the page still.
    expect(document.body.style.overflow).toBe("hidden");
  });
});
