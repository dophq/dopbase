import { afterEach, describe, expect, it, vi } from "vitest";
import { typeText } from "./type-text";

afterEach(() => {
  document.body.replaceChildren();
  Reflect.deleteProperty(document, "execCommand");
});

function box(value: string): HTMLTextAreaElement {
  const el = document.createElement("textarea");
  el.value = value;
  document.body.append(el);
  return el;
}

/** Types over the selection of the focused box, like a browser. */
function typeLikeABrowser(): void {
  document.execCommand = vi.fn((_command, _ui, text = "") => {
    const el = document.activeElement as HTMLTextAreaElement;
    el.setRangeText(text, el.selectionStart, el.selectionEnd, "end");
    return true;
  });
}

describe("typeText", () => {
  it("leaves the box that has the focus alone when its own box is disabled", () => {
    typeLikeABrowser();
    const other = box("filter");
    const disabled = box("A=1");
    disabled.disabled = true;
    other.focus();

    expect(typeText(disabled, "A=2")).toBe(false);

    expect([other.value, disabled.value]).toEqual(["filter", "A=1"]);
  });
});
