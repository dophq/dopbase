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
function typeLikeABrowser(): string[] {
  const edits: string[] = [];
  document.execCommand = vi.fn((_command, _ui, text = "") => {
    const el = document.activeElement as HTMLTextAreaElement;
    const old = el.value.slice(el.selectionStart, el.selectionEnd);
    edits.push(`${old}>${text}`);
    el.setRangeText(text, el.selectionStart, el.selectionEnd, "end");
    return true;
  });
  return edits;
}

describe("typeText", () => {
  it.each([
    ["a changed key", "a=${OLD}b", "a=${NEWER}b", "OLD>NEWER"],
    ["text that is only removed", "keep drop", "keep", " drop>"],
    ["spaces beside spaces", "a  b", "a    b", ">  "],
    ["a change at both ends", "x-y", "1-2", "x-y>1-2"],
  ])("types only the part that differs: %s", (_, old, next, edit) => {
    const edits = typeLikeABrowser();
    const el = box(old);

    expect(typeText(el, next)).toBe(true);

    expect(el.value).toBe(next);
    expect(edits).toEqual([edit]);
  });

  it("types nothing when the text is the same", () => {
    const edits = typeLikeABrowser();

    expect(typeText(box("A=1"), "A=1")).toBe(true);

    expect(edits).toEqual([]);
  });

  it("says so when the browser refuses the edit", () => {
    document.execCommand = () => false;
    const el = box("A=1");

    expect(typeText(el, "A=2")).toBe(false);

    expect(el.value).toBe("A=1");
  });

  it.each([
    ["adds", "", "x".repeat(30_001)],
    ["removes", "x".repeat(30_001), ""],
  ])("leaves a change to its caller when it %s too much", (_, old, next) => {
    const edits = typeLikeABrowser();

    expect(typeText(box(old), next)).toBe(false);

    expect(edits).toEqual([]);
  });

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
