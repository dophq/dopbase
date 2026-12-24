import { createApp, h, nextTick, ref } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useEditorView } from "./editor-view";
import EnvFileEditor from "./EnvFileEditor.vue";

let app: ReturnType<typeof createApp> | null = null;
const content = ref("");

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.replaceChildren();
  // Every editor on the page shares the view.
  const view = useEditorView();
  view.wrap.value = true;
  view.height.value = null;
  vi.restoreAllMocks();
});

function mount(
  initial: string,
  references = true,
  extra: Record<string, unknown> = {},
) {
  content.value = initial;
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({
    render: () =>
      h(EnvFileEditor, {
        modelValue: content.value,
        references,
        environmentName: "prod",
        "onUpdate:modelValue": (next: string) => {
          content.value = next;
        },
        ...extra,
      }),
  });
  app.mount(host);
  return nextTick();
}

function input(): HTMLTextAreaElement {
  return document.querySelector('[data-testid="env-editor-input"]')!;
}

async function type(text: string, caret = text.length): Promise<void> {
  const el = input();
  el.focus();
  el.value = text;
  el.setSelectionRange(caret, caret);
  el.dispatchEvent(new Event("input", { bubbles: true }));
  await nextTick();
}

function coloured(): string[] {
  return Array.from(document.querySelectorAll(".text-accent-strong"))
    .map((node) => node.textContent ?? "")
    .filter((text) => text.startsWith("${"));
}

function hints(): string[] {
  return Array.from(
    document.querySelectorAll('[data-testid="env-editor-reference-hints"] p'),
  ).map((node) => node.textContent?.replace(/\s+/g, " ").trim() ?? "");
}

describe("EnvFileEditor with secret references", () => {
  it("colours references to keys in the draft and notes the rest by line", async () => {
    await mount(
      "DB_USER=app\nDB_URL='pgsql://${DB_USER}:${DB_PASSWORD}@db'\nBACKUP=tar ${HOME}\n",
    );
    expect(coloured()).toEqual(["${DB_USER}"]);
    const [password, home, ...rest] = hints();
    expect(password).toMatch(/^Line 2: .*DB_PASSWORD/);
    expect(home).toMatch(/^Line 3: .*HOME/);
    expect(rest).toEqual([]);
  });

  it("follows the draft: a key added now is known, one deleted is not", async () => {
    await mount("DB_URL=${DB_PASS}\n");
    expect(hints()).toHaveLength(1);
    await type("DB_PASS=s3cret\nDB_URL=${DB_PASS}\n");
    expect(hints()).toEqual([]);
    expect(coloured()).toEqual(["${DB_PASS}"]);
    await type("DB_URL=${DB_PASS}\n");
    expect(coloured()).toEqual([]);
    expect(hints()).toHaveLength(1);
  });

  it("offers the closest key and rewrites the name", async () => {
    await mount("DB_PASS=x\nDB_URL=${DB_PASSWORD}\n");
    Array.from(document.querySelectorAll("button"))
      .find((button) => button.textContent?.trim() === "Use DB_PASS")!
      .click();
    await nextTick();
    expect(content.value).toBe("DB_PASS=x\nDB_URL=${DB_PASS}\n");
  });

  const useDbPass = () =>
    Array.from(document.querySelectorAll("button")).find(
      (button) => button.textContent?.trim() === "Use DB_PASS",
    )!;

  it("keeps the caret on the same text when Use KEY shortens what is before it", async () => {
    await mount("");
    const before = "DB_PASS=x\nURL=pg://${DB_PASSWORD}@";
    await type(`${before}db.internal/app`, before.length);

    useDbPass().click();
    await nextTick();

    expect(input().value.slice(input().selectionStart)).toBe("db.internal/app");
  });

  it("doesn't rewrite the draft while it is being saved", async () => {
    await mount("DB_PASS=x\nDB_URL=${DB_PASSWORD}\n", true, { disabled: true });

    useDbPass().click();
    await nextTick();

    expect(content.value).toBe("DB_PASS=x\nDB_URL=${DB_PASSWORD}\n");
  });

  it("suggests the draft's keys after ${ and inserts the picked one", async () => {
    await mount("");
    await type("DB_USER=app\nDB_PASS=x\nDB_URL=${DB_");
    const options = Array.from(
      document.querySelectorAll('[role="option"]'),
    ).map((option) => option.textContent?.trim());
    // The line's own key isn't offered.
    expect(options).toEqual(["DB_PASS", "DB_USER"]);
    input().dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await nextTick();
    expect(content.value).toBe("DB_USER=app\nDB_PASS=x\nDB_URL=${DB_PASS}");
  });

  it("does none of this while references are off", async () => {
    await mount("DB_URL=${DB_PASSWORD}\n", false);
    expect(hints()).toEqual([]);
    expect(coloured()).toEqual([]);
    await type("DB_URL=${");
    expect(document.querySelector('[role="option"]')).toBeNull();
  });
});

describe("EnvFileEditor keys, issues and chrome", () => {
  const onSave = vi.fn();

  function mountPlain(
    initial: string,
    extra: Record<string, unknown> = {},
  ): Promise<void> {
    return mount(initial, true, { onSave, ...extra });
  }

  const key = (name: string, init: KeyboardEventInit = {}) =>
    input().dispatchEvent(
      new KeyboardEvent("keydown", {
        key: name,
        bubbles: true,
        cancelable: true,
        ...init,
      }),
    );
  const options = () =>
    Array.from(document.querySelectorAll<HTMLElement>('[role="option"]'));

  const draft = "A_ONE=1\nA_THREE=3\nA_TWO=2\nX=${A_";
  const activeOption = () =>
    input().getAttribute("aria-activedescendant")?.split("-").pop();

  it("moves to the next suggestion on ArrowDown", async () => {
    await mountPlain("");
    await type(draft);

    key("ArrowDown");
    await nextTick();

    expect(activeOption()).toBe("1");
  });

  it("wraps to the last suggestion on ArrowUp from the first", async () => {
    await mountPlain("");
    await type(draft);

    key("ArrowUp");
    await nextTick();

    expect(activeOption()).toBe("2");
  });

  it("picks the active suggestion on Tab", async () => {
    await mountPlain("");
    await type(draft);
    key("ArrowDown");
    await nextTick();

    key("Tab");
    await nextTick();

    expect(content.value).toBe("A_ONE=1\nA_THREE=3\nA_TWO=2\nX=${A_THREE}");
  });

  it("picks a suggestion with the mouse", async () => {
    await mountPlain("");
    await type(draft);

    options()[2]!.click();
    await nextTick();

    expect(content.value).toBe("A_ONE=1\nA_THREE=3\nA_TWO=2\nX=${A_TWO}");
  });

  it("closes the suggestions on Escape", async () => {
    await mountPlain("");
    await type(draft);

    key("Escape");
    await nextTick();

    expect(options()).toHaveLength(0);
  });

  /** Moves the caret the way a click or an arrow key does. */
  async function moveCaret(to: number): Promise<void> {
    input().setSelectionRange(to, to);
    input().dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
    await nextTick();
  }

  const finished = "user=app\nuser_id=7\nDB_URL='pg://${user}@db'";
  const insideUser = finished.indexOf("${user}") + "${us".length;

  it("stays closed when the caret moves into a finished reference", async () => {
    await mountPlain(finished);
    input().focus();

    await moveCaret(insideUser);

    expect(options()).toHaveLength(0);
  });

  it("leaves the arrow keys to the caret inside a finished reference", async () => {
    await mountPlain(finished);
    input().focus();
    await moveCaret(insideUser);

    // dispatchEvent returns false when a handler took the key.
    expect(key("ArrowDown")).toBe(true);
  });

  it("closes the suggestions when the caret moves away and back", async () => {
    await mountPlain("");
    await type(draft);

    await moveCaret(0);
    await moveCaret(draft.length);

    expect(options()).toHaveLength(0);
  });

  it("keeps the suggestions open on the keyup of the key just typed", async () => {
    await mountPlain("");
    await type(draft);

    await moveCaret(draft.length);

    expect(options()).toHaveLength(3);
  });

  it("closes the suggestions when text after the caret is selected", async () => {
    await mountPlain("");
    await type(`${draft} tail`, draft.length);
    expect(options()).toHaveLength(3);

    input().setSelectionRange(draft.length, input().value.length);
    input().dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
    await nextTick();

    expect(options()).toHaveLength(0);
  });

  it("stays closed when the editor gets the focus back", async () => {
    await mountPlain("");
    await type(draft);

    input().dispatchEvent(new Event("blur"));
    input().dispatchEvent(new Event("focus"));
    await nextTick();

    expect(options()).toHaveLength(0);
  });

  it.each([
    ["a composing key", { isComposing: true }],
    ["Safari's last composing key", { keyCode: 229 }],
  ])("leaves Enter to an input method for %s", async (_, composing) => {
    await mountPlain("");
    await type(draft);

    // dispatchEvent returns false when a handler took the key.
    expect(key("Enter", composing)).toBe(true);
    expect(content.value).toBe(draft);
  });

  it("doesn't indent on Tab while an input method composes", async () => {
    await mountPlain("A=1");

    key("Tab", { isComposing: true });

    expect(content.value).toBe("A=1");
  });

  it("splits the caret's line around the caret while suggestions show", async () => {
    await mountPlain("");
    await type("A_ONE=1\nX=${A_ tail", "A_ONE=1\nX=${A_".length);

    const marker = document.querySelector('[data-testid="caret-marker"]')!;
    const line = Array.from(marker.parentElement!.childNodes).filter(
      (node) => node.nodeType !== Node.COMMENT_NODE,
    );
    const before = line
      .slice(0, line.indexOf(marker))
      .map((node) => node.textContent)
      .join("");
    expect([before, marker.parentElement!.textContent]).toEqual([
      "X=${A_",
      "X=${A_ tail",
    ]);
  });

  it("closes the suggestions when the editor loses focus", async () => {
    await mountPlain("");
    await type("A_ONE=1\nX=${A_");

    input().dispatchEvent(new Event("blur"));
    await nextTick();

    expect(options()).toHaveLength(0);
  });

  it("saves on Ctrl+S", async () => {
    await mountPlain("A=1");

    key("s", { ctrlKey: true });

    expect(onSave).toHaveBeenCalledOnce();
  });

  it("indents on Tab", async () => {
    await mountPlain("A=1");
    input().setSelectionRange(0, 0);

    key("Tab");

    expect(content.value).toBe("  A=1");
  });

  it("doesn't indent on Tab while disabled", async () => {
    await mountPlain("A=1", { disabled: true });
    input().setSelectionRange(0, 0);

    key("Tab");

    expect(content.value).toBe("A=1");
  });

  it("shows the caret's line and column in the status bar", async () => {
    await mountPlain("A=1\nB=22");
    input().setSelectionRange("A=1\nB=".length, "A=1\nB=".length);

    input().dispatchEvent(new Event("click"));
    await nextTick();

    expect(document.body.textContent).toContain("Ln 2, Col 3");
  });

  it("lists the first problems and counts the ones not shown", async () => {
    const issues = Array.from({ length: 10 }, (_, index) => ({
      line: index + 1,
      message: "Missing =",
    }));
    await mountPlain("bad\n", { issues });

    const strip = document.querySelector('[data-testid="env-editor-issues"]')!;
    const shown = Array.from(strip.querySelectorAll("p")).map((line) =>
      line.textContent?.trim(),
    );
    expect(shown.filter((line) => line?.startsWith("Line "))).toHaveLength(8);
    expect(shown.at(-1)).toMatch(/^\+2 more/);
  });

  it("marks the tab while the draft has unsaved changes", async () => {
    await mountPlain("A=1", { dirty: true });

    expect(
      document.querySelector('[data-testid="env-editor-dirty"]'),
    ).toBeInstanceOf(HTMLElement);
  });

  it("leaves the tab unmarked when nothing has changed", async () => {
    await mountPlain("A=1", { dirty: false });

    expect(
      document.querySelector('[data-testid="env-editor-dirty"]'),
    ).toBeNull();
  });

  it("names what the file belongs to in its tab", async () => {
    await mountPlain("A=1", { subtitle: "payments/prod" });

    expect(document.body.textContent).toContain("payments/prod");
  });

  it("lets the parent put the caret in the editor", async () => {
    let editor: { focus: () => void } | null = null;
    await mountPlain("A=1", {
      ref: (el: unknown) => (editor = el as { focus: () => void } | null),
    });

    editor!.focus();

    expect(document.activeElement).toBe(input());
  });
});

describe("EnvFileEditor inserting text", () => {
  type Editor = {
    insertionLine: () => number | null;
    insertText: (text: string) => Promise<void>;
  };

  async function mountEditor(
    initial: string,
    extra: Record<string, unknown> = {},
  ): Promise<Editor> {
    let editor: Editor | null = null;
    await mount(initial, true, {
      ref: (el: unknown) => (editor = el as Editor | null),
      ...extra,
    });
    return editor!;
  }

  function select(from: number, to = from): void {
    input().focus();
    input().setSelectionRange(from, to);
  }

  it("has no line to insert on until the caret is placed", async () => {
    const editor = await mountEditor("A=1\nB=");
    expect(editor.insertionLine()).toBeNull();

    select(6);

    expect(editor.insertionLine()).toBe(2);
  });

  it("has no line to insert on after the text was replaced from outside", async () => {
    const editor = await mountEditor("A=1\nB=");
    select(2);
    expect(editor.insertionLine()).toBe(1);

    content.value = "A=1\nB=old";
    await nextTick();

    expect(editor.insertionLine()).toBeNull();
  });

  it("keeps the line to insert on while someone types", async () => {
    const editor = await mountEditor("A=1\nB=");
    select(6);

    await type("A=1\nB=2");

    expect(editor.insertionLine()).toBe(2);
  });

  it("inserts at the caret and leaves the caret after the text", async () => {
    const editor = await mountEditor("A=\nB=2");
    select(2);

    await editor.insertText("secret");

    expect(content.value).toBe("A=secret\nB=2");
    expect(document.activeElement).toBe(input());
    expect(input().selectionStart).toBe(8);
  });

  it("replaces the selected text", async () => {
    const editor = await mountEditor("A=old\nB=2");
    select(2, 5);

    await editor.insertText("new-value");

    expect(content.value).toBe("A=new-value\nB=2");
  });

  it("leaves a disabled editor as it is", async () => {
    const editor = await mountEditor("A=", { disabled: true });

    await editor.insertText("secret");

    expect(content.value).toBe("A=");
  });
});

describe("EnvFileEditor wrap and height", () => {
  const find = (id: string) =>
    document.querySelector<HTMLElement>(`[data-testid="${id}"]`)!;

  /** The white-space class of the coloured copy and of the text box. */
  function layouts(): Array<string | undefined> {
    const copy =
      find("env-editor-area").querySelector(
        ".select-none",
      )!.nextElementSibling!;
    return [copy, input()].map((layer) =>
      Array.from(layer.classList).find((name) => name.startsWith("whitespace")),
    );
  }

  const wrapButton = () => find("env-editor-wrap");
  const bar = () => find("env-editor-resize");
  const areaHeight = () => find("env-editor-area").style.height;

  /** happy-dom lays nothing out, so the area is given a drawn height. */
  async function mountDrawn(height: number): Promise<void> {
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(
      height,
    );
    await mount("A=1");
  }

  async function press(key: string): Promise<void> {
    bar().dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    await nextTick();
  }

  it("wraps long lines in both layers until Wrap lines is turned off", async () => {
    await mount("A=1");
    expect(wrapButton().getAttribute("aria-pressed")).toBe("true");
    expect(layouts()).toEqual(["whitespace-pre-wrap", "whitespace-pre-wrap"]);

    wrapButton().click();
    await nextTick();

    expect(wrapButton().getAttribute("aria-pressed")).toBe("false");
    expect(layouts()).toEqual(["whitespace-pre", "whitespace-pre"]);
  });

  it("changes the height from where it is with the arrow keys", async () => {
    await mountDrawn(500);

    await press("ArrowDown");
    expect(areaHeight()).toBe("524px");

    await press("ArrowUp");
    // The mocked area still measures 500.
    expect(areaHeight()).toBe("476px");
  });

  it("stops shrinking at the minimum height", async () => {
    await mountDrawn(200);

    await press("ArrowUp");

    expect(areaHeight()).toBe("192px");
  });

  it("stops growing at the maximum height it reports", async () => {
    await mountDrawn(3990);

    await press("ArrowDown");

    expect(areaHeight()).toBe("4000px");
    expect(bar().getAttribute("aria-valuemax")).toBe("4000");
  });

  function pointer(type: string, clientY: number): void {
    bar().setPointerCapture = vi.fn();
    bar().dispatchEvent(new PointerEvent(type, { clientY, button: 0 }));
  }

  it("still fits the text after a press that barely moves", async () => {
    await mountDrawn(500);

    pointer("pointerdown", 600);
    pointer("pointermove", 603);
    pointer("lostpointercapture", 603);
    await nextTick();

    expect(areaHeight()).toBe("");
  });

  it("follows a drag all the way back to where it started", async () => {
    await mountDrawn(500);

    pointer("pointerdown", 600);
    pointer("pointermove", 500);
    pointer("pointermove", 599);
    await nextTick();

    expect(areaHeight()).toBe("499px");
  });

  it("follows the pointer while the bar is held, and only then", async () => {
    await mountDrawn(500);

    pointer("pointermove", 900);
    pointer("pointerdown", 600);
    pointer("pointermove", 450);
    pointer("lostpointercapture", 450);
    pointer("pointermove", 300);
    await nextTick();

    expect(areaHeight()).toBe("350px");
  });

  it.each([
    ["a double-click", () => bar().dispatchEvent(new MouseEvent("dblclick"))],
    ["Enter", () => press("Enter")],
  ])("fits the text again on %s", async (_, reset) => {
    await mountDrawn(500);
    await press("ArrowDown");

    await reset();
    await nextTick();

    expect(areaHeight()).toBe("");
  });

  const room = () => find("env-editor").parentElement!;

  it("asks for room for the smallest code area and everything around it", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
      new DOMRect(0, 0, 600, 50),
    );

    await mount("A=1");
    await nextTick();

    // 192px of code, then two bars, the drag bar, two lists and the slot.
    expect(room().style.minHeight).toBe(`${192 + 6 * 50}px`);
  });

  it("lets a chosen height stretch the page", async () => {
    await mountDrawn(500);
    expect(room().classList).toContain("contain-size");

    await press("ArrowDown");

    expect(room().classList).not.toContain("contain-size");
  });
});
