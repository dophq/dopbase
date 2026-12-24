/**
 * The longest change to type, in characters. Chromium needs about 0.4 s for
 * this much, and four times as long for twice as much.
 */
const LONGEST_TYPED = 30_000;

/**
 * Changes a text box to `text` by typing the part that differs, so undo and
 * redo work. Text set from code never enters the browser's undo history, and
 * the edits before it can no longer be undone.
 *
 * The box fires its `input` event before this returns. False when the browser
 * didn't take the edit, or the change is too long to type: the box is
 * unchanged and the caller has to set `text`. Undo can't take that one back.
 */
export function typeText(el: HTMLTextAreaElement, text: string): boolean {
  const old = el.value;
  if (old === text) return true;
  const shorter = Math.min(old.length, text.length);
  let start = 0;
  while (start < shorter && old[start] === text[start]) start++;
  let same = 0;
  while (
    same < shorter - start &&
    old[old.length - 1 - same] === text[text.length - 1 - same]
  )
    same++;
  const end = old.length - same;
  const typed = text.slice(start, text.length - same);
  if (Math.max(typed.length, end - start) > LONGEST_TYPED) return false;
  el.focus();
  // A disabled box refuses focus, and the browser would type into whichever
  // box had it before.
  if (document.activeElement !== el) return false;
  el.setSelectionRange(start, end);
  document.execCommand?.("insertText", false, typed);
  return el.value === text;
}

/** Whether an `input` event came from undo or redo and not from typing. */
export function isUndoOrRedo(event: Event): boolean {
  const { inputType } = event as InputEvent;
  return inputType === "historyUndo" || inputType === "historyRedo";
}

/**
 * Whether a key belongs to an input method (Chinese, Japanese) that is still
 * composing. Safari ends the composition before the Enter that confirms it, and
 * only marks that key with code 229.
 */
export function isComposing(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}
