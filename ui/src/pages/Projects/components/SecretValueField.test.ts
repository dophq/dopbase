import { createApp, h, nextTick, ref } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import SecretValueField from "./SecretValueField.vue";

let app: ReturnType<typeof createApp> | null = null;
const value = ref("");

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = "";
  value.value = "";
});

function mount(
  initial = "",
  keys = ["DB_USER", "DB_PASS", "DB_URL"],
  disabled = false,
) {
  value.value = initial;
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({
    render: () =>
      h(SecretValueField, {
        modelValue: value.value,
        keys,
        environmentName: "prod",
        disabled,
        hint: "Sent over HTTPS and stored encrypted.",
        "onUpdate:modelValue": (next: string) => {
          value.value = next;
        },
      }),
  });
  app.mount(host);
  return host;
}

function textarea(): HTMLTextAreaElement {
  return document.querySelector("textarea")!;
}

/** Types `text` as the whole value with the caret at the end. */
async function type(text: string): Promise<void> {
  const el = textarea();
  el.focus();
  el.value = text;
  el.setSelectionRange(text.length, text.length);
  el.dispatchEvent(new Event("input", { bubbles: true }));
  el.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
  await nextTick();
}

function key(name: string, init: KeyboardEventInit = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", {
    key: name,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  textarea().dispatchEvent(event);
  return event;
}

function options(): string[] {
  return Array.from(document.querySelectorAll('[role="option"]')).map(
    (option) => option.textContent?.trim() ?? "",
  );
}

function references(): string[] {
  return Array.from(
    document.querySelectorAll(
      '[data-testid="secret-value-overlay"] [data-reference]',
    ),
  ).map((span) => span.textContent ?? "");
}

describe("SecretValueField", () => {
  it("ties its label to the text box", async () => {
    const host = mount();
    await nextTick();
    expect(textarea().id).not.toBe("");
    expect(host.querySelector("label")?.htmlFor).toBe(textarea().id);
  });

  it("colours the references that resolve", async () => {
    mount("pgsql://${DB_USER}:${DB_PASSWORD}@db ${PORT:-5432} ${HOME}");
    await nextTick();
    // A missing key with a fallback still resolves, to the fallback.
    expect(references()).toEqual(["${DB_USER}", "${PORT:-5432}"]);
  });

  it("suggests this environment's keys after ${", async () => {
    mount();

    await type("pgsql://${DB_");

    expect(options()).toEqual(["DB_PASS", "DB_URL", "DB_USER"]);
  });

  it("floats the list at the caret, outside the field", async () => {
    mount();

    await type("pgsql://${DB_");

    const list = document.querySelector(
      '[data-testid="reference-suggestions"]',
    )!;
    expect(
      document
        .querySelector('[data-testid="secret-value-field"]')
        ?.contains(list),
    ).toBe(false);
    expect(
      document.querySelector('[data-testid="caret-marker"]'),
    ).not.toBeNull();
  });

  it("points the text box at the list it opened", async () => {
    mount();

    await type("pgsql://${DB_");

    const listbox = document.querySelector('[role="listbox"]')!;
    expect(listbox.id).not.toBe("");
    expect(textarea().getAttribute("aria-controls")).toBe(listbox.id);
  });

  it("moves down the list with ArrowDown and inserts the key on Enter", async () => {
    mount();
    await type("pgsql://${DB_");

    key("ArrowDown");
    await nextTick();
    expect(
      document.querySelector('[role="option"][aria-selected="true"]')
        ?.textContent,
    ).toContain("DB_URL");
    const enter = key("Enter");
    await nextTick();

    expect(enter.defaultPrevented).toBe(true);
    expect(value.value).toBe("pgsql://${DB_URL}");
    await nextTick();
    expect(options()).toEqual([]);
  });

  it("closes the list on Escape without letting the dialog see it", async () => {
    mount();
    const outside = vi.fn();
    document.addEventListener("keydown", outside);
    await type("${");
    expect(options()).toHaveLength(3);
    key("Escape");
    await nextTick();
    expect(options()).toEqual([]);
    expect(outside).not.toHaveBeenCalled();
    // With the list closed, Escape reaches the dialog again.
    key("Escape");
    expect(outside).toHaveBeenCalledTimes(1);
    document.removeEventListener("keydown", outside);
  });

  it("picks a key with a click and keeps a brace that was already there", async () => {
    mount();
    const el = textarea();
    el.focus();
    el.value = "${D}";
    el.setSelectionRange(3, 3);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    await nextTick();
    document
      .querySelector<HTMLElement>('[role="option"]:nth-child(2)')!
      .click();
    await nextTick();
    expect(value.value).toBe("${DB_URL}");
  });

  function referenceHint(): HTMLElement | null {
    return document.querySelector('[data-testid="reference-hint"]');
  }

  function usualHint(): HTMLElement | undefined {
    return Array.from(document.querySelectorAll("p")).find((p) =>
      p.textContent?.includes("Sent over HTTPS and stored encrypted."),
    );
  }

  it("notes a name that matches no secret in this environment", async () => {
    mount();
    await type("pgsql://${DB_USER}:${DB_PASSWORD}@db");
    expect(referenceHint()?.textContent).toMatch(/DB_PASSWORD\s+in\s+prod/);
  });

  it("shows the note in place of the usual hint", async () => {
    mount();
    await type("pgsql://${DB_PASSWORD}@db");
    expect(referenceHint()).not.toBeNull();
    expect(usualHint()).toBeUndefined();
  });

  const useDbPass = () =>
    Array.from(document.querySelectorAll("button")).find(
      (button) => button.textContent?.trim() === "Use DB_PASS",
    )!;

  it("rewrites the reference to the closest key on request", async () => {
    mount();
    await type("pgsql://${DB_USER}:${DB_PASSWORD}@db");
    useDbPass().click();
    await nextTick();
    expect(value.value).toBe("pgsql://${DB_USER}:${DB_PASS}@db");
  });

  it("keeps the caret on the same text when Use KEY shortens what is before it", async () => {
    mount("pg://${DB_PASSWORD}@db.internal/app");
    await nextTick();
    const at = "pg://${DB_PASSWORD}@".length;
    textarea().setSelectionRange(at, at);

    useDbPass().click();
    await nextTick();

    expect(textarea().value.slice(textarea().selectionStart)).toBe(
      "db.internal/app",
    );
  });

  it("doesn't rewrite the value while the box is disabled", async () => {
    mount("${DB_PASSWORD}", ["DB_PASS"], true);
    await nextTick();

    useDbPass().click();
    await nextTick();

    expect(value.value).toBe("${DB_PASSWORD}");
  });

  it("drops the note once the reference matches a secret", async () => {
    mount();
    await type("${DB_PASSWORD}");
    await type("${DB_PASS}");
    expect(referenceHint()).toBeNull();
  });

  it("gives a fallback reference no note", async () => {
    mount();
    await type("${PORT:-5432}");
    expect(referenceHint()).toBeNull();
  });

  function usualHintText(): string | undefined {
    return usualHint()?.textContent?.replace(/\s+/g, " ").trim();
  }

  it("adds how to write a reference to the hint when there are keys", async () => {
    mount("", ["DB_USER"]);
    await nextTick();
    expect(usualHintText()).toMatch(
      /^Sent over HTTPS and stored encrypted\. ./,
    );
  });

  it("shows the hint alone when there are no keys to reference", async () => {
    mount("", []);
    await nextTick();
    expect(usualHintText()).toBe("Sent over HTTPS and stored encrypted.");
  });

  it("wraps to the last key on ArrowUp", async () => {
    mount();
    await type("${DB_");
    key("ArrowUp");
    await nextTick();
    expect(
      document.querySelector('[role="option"][aria-selected="true"]')
        ?.textContent,
    ).toContain("DB_USER");
  });

  it("picks the hovered key with Tab", async () => {
    mount();
    await type("${DB_");
    key("ArrowUp");
    await nextTick();
    document
      .querySelector<HTMLElement>('[role="option"]')!
      .dispatchEvent(new MouseEvent("mousemove", { bubbles: true }));
    await nextTick();

    key("Tab");
    await nextTick();

    expect(value.value).toBe("${DB_PASS}");
  });

  it("leaves the arrow keys to the caret inside a finished reference", async () => {
    mount("pgsql://${DB_USER}@db");
    const el = textarea();
    el.focus();
    el.setSelectionRange(12, 12);
    el.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
    await nextTick();

    expect(options()).toEqual([]);
    expect(key("ArrowDown").defaultPrevented).toBe(false);
  });

  it("closes the list on blur", async () => {
    mount();
    await type("${DB_");
    textarea().dispatchEvent(new Event("blur"));
    await nextTick();
    expect(options()).toEqual([]);
  });

  it("stays closed when the box gets the focus back", async () => {
    mount();
    await type("${DB_");
    textarea().dispatchEvent(new Event("blur"));
    textarea().dispatchEvent(new Event("focus"));
    await nextTick();
    expect(options()).toEqual([]);
  });

  /** Selects the way Shift and an arrow key do. */
  async function select(from: number, to: number): Promise<void> {
    textarea().setSelectionRange(from, to);
    textarea().dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
    await nextTick();
  }

  it("closes the list when the caret moves away and back", async () => {
    mount();
    await type("${DB_");
    await select(0, 0);
    await select(5, 5);
    expect(options()).toEqual([]);
  });

  it("closes the list when text after the caret is selected", async () => {
    mount();
    const el = textarea();
    el.focus();
    el.value = "${DB_ tail";
    el.setSelectionRange(5, 5);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    await nextTick();
    expect(options()).toHaveLength(3);

    await select(5, 10);

    expect(options()).toEqual([]);
  });

  it("keeps the list closed after undo", async () => {
    mount();
    const el = textarea();
    el.focus();
    el.value = "${DB_";
    el.setSelectionRange(5, 5);
    el.dispatchEvent(
      new InputEvent("input", { bubbles: true, inputType: "historyUndo" }),
    );
    await nextTick();
    expect(options()).toEqual([]);
  });

  it("leaves Enter to an input method that is composing", async () => {
    mount();
    await type("${DB_");
    expect(key("Enter", { isComposing: true }).defaultPrevented).toBe(false);
    expect(value.value).toBe("${DB_");
  });

  it("lets keys through while the list is shut", async () => {
    mount();
    await type("plain");
    expect(key("ArrowDown").defaultPrevented).toBe(false);
  });
});
