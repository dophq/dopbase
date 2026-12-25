import { createApp, h, nextTick, type VNode } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import DbMenu from "./DbMenu.vue";
import DbMenuItem from "./DbMenuItem.vue";

let app: ReturnType<typeof createApp> | null = null;

/** Mounts a menu labelled `label` around the given items. */
function mount(label: string, children: () => VNode[]): HTMLElement {
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp(() => h(DbMenu, { label }, { default: children }));
  app.mount(host);
  return host;
}

function mountMenu(onRename = vi.fn(), onDelete = vi.fn()) {
  const host = mount("Actions for API_KEY", () => [
    h(DbMenuItem, { onSelect: onRename }, () => "Rename"),
    h(DbMenuItem, { tone: "danger", onSelect: onDelete }, () => "Delete"),
  ]);
  const trigger = host.querySelector<HTMLButtonElement>(
    'button[aria-label="Actions for API_KEY"]',
  )!;
  return { trigger, onRename, onDelete };
}

const menu = () => document.querySelector<HTMLElement>('[role="menu"]');
const items = () =>
  Array.from(document.querySelectorAll<HTMLElement>('[role="menuitem"]'));

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

describe("DbMenu", () => {
  it("opens from its trigger and focuses the first item", async () => {
    const { trigger } = mountMenu();
    expect(menu()).toBeNull();

    trigger.click();
    await nextTick();
    await nextTick();

    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    expect(menu()).not.toBeNull();
    expect(document.activeElement).toBe(items()[0]);
  });

  it("reports the chosen item and closes", async () => {
    const { trigger, onDelete } = mountMenu();
    trigger.click();
    await nextTick();

    items()[1]!.click();
    await nextTick();

    expect(onDelete).toHaveBeenCalledOnce();
    expect(menu()).toBeNull();
  });

  it("closes on Tab and lets it go on from the trigger", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    await nextTick();

    const event = new KeyboardEvent("keydown", {
      key: "Tab",
      cancelable: true,
    });
    document.dispatchEvent(event);
    // The browser moves on from here once the event is over.
    expect(document.activeElement).toBe(trigger);
    expect(event.defaultPrevented).toBe(false);
    await nextTick();

    expect(menu()).toBeNull();
  });

  it("moves between items with the arrow keys", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    await nextTick();

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown" }));
    expect(document.activeElement).toBe(items()[1]);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown" }));
    expect(document.activeElement).toBe(items()[0]);
  });

  it("closes on Escape and returns focus to the trigger", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await nextTick();

    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it("closes on an outside click", async () => {
    const { trigger, onRename } = mountMenu();
    trigger.click();
    await nextTick();

    document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    await nextTick();

    expect(menu()).toBeNull();
    expect(onRename).not.toHaveBeenCalled();
  });

  it("stays open while its own list scrolls, and closes when the page does", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();

    menu()!.dispatchEvent(new Event("scroll"));
    await nextTick();
    expect(menu()).not.toBeNull();

    document.dispatchEvent(new Event("scroll"));
    await nextTick();
    expect(menu()).toBeNull();
  });

  it("styles destructive items as danger", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();

    expect(items()[1]!.className).toContain("text-crit");
    expect(items()[0]!.className).not.toContain("text-crit");
  });

  async function openPickOne(): Promise<HTMLElement[]> {
    const host = mount("Environment", () => [
      h(DbMenuItem, { selected: false }, () => "dev"),
      h(DbMenuItem, { selected: true }, () => "prod"),
    ]);
    host.querySelector<HTMLButtonElement>("button")!.click();
    await nextTick();
    await nextTick();
    return Array.from(
      document.querySelectorAll<HTMLElement>('[role="menuitemradio"]'),
    );
  }

  it("marks the current choice in a pick-one menu", async () => {
    const choices = await openPickOne();

    expect(choices.map((item) => item.getAttribute("aria-checked"))).toEqual([
      "false",
      "true",
    ]);
    expect(choices[1]!.className).toContain("bg-accent-soft");
    expect(choices[0]!.className).not.toContain("bg-accent-soft");
  });

  it("opens a pick-one menu on the current choice", async () => {
    const choices = await openPickOne();

    expect(document.activeElement).toBe(choices[1]);
  });

  it("opens on its search field when it has one", async () => {
    const host = mount("Project", () => [
      h("input", { type: "search", "aria-label": "Search projects" }),
      h(DbMenuItem, () => "payments"),
    ]);
    host.querySelector<HTMLButtonElement>("button")!.click();
    await nextTick();
    await nextTick();

    expect(document.activeElement).toBe(
      document.querySelector('input[type="search"]'),
    );
  });

  it("leaves other inputs in the list alone when it opens", async () => {
    const host = mount("Columns", () => [
      h("input", { type: "checkbox", "aria-label": "Show all" }),
      h(DbMenuItem, { selected: false }, () => "Key"),
      h(DbMenuItem, { selected: true }, () => "Value"),
    ]);
    host.querySelector<HTMLButtonElement>("button")!.click();
    await nextTick();
    await nextTick();

    const choices = Array.from(
      document.querySelectorAll<HTMLElement>('[role="menuitemradio"]'),
    );
    expect(document.activeElement).toBe(choices[1]);
  });
  it("closes on Tab", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab" }));
    await nextTick();
    expect(menu()).toBeNull();
  });

  it("stays open for a key it doesn't use", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "a" }));
    await nextTick();
    expect(menu()).not.toBeNull();
  });

  it("wraps up to the last item", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    await nextTick();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp" }));
    expect(document.activeElement).toBe(items()[1]);
  });

  it("stays open on a click inside its list", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    menu()!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    await nextTick();
    expect(menu()).not.toBeNull();
  });

  it("closes when the window resizes", async () => {
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    window.dispatchEvent(new Event("resize"));
    await nextTick();
    expect(menu()).toBeNull();
  });

  it("flips above its trigger near the bottom of the screen", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      top: window.innerHeight - 20,
      bottom: window.innerHeight - 10,
      left: 0,
      right: 32,
      width: 32,
      height: 10,
    } as DOMRect);
    const { trigger } = mountMenu();
    trigger.click();
    await nextTick();
    expect(menu()!.style.top).toBe(`${window.innerHeight - 24}px`);
  });

  it("places nothing once it is gone before the list renders", async () => {
    const { trigger } = mountMenu();
    const onError = vi.fn();
    app!.config.errorHandler = onError;
    trigger.click();
    await nextTick();
    app!.unmount();
    app = null;
    await nextTick();
    expect(onError).not.toHaveBeenCalled();
  });
});
