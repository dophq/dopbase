/**
 * Changes a text box to `text` by typing the part that differs, so undo and
 * redo work. Text set from code never enters the browser's undo history, and
 * the edits before it can no longer be undone.
 *
 * The box fires its `input` event before this returns. False when the browser
 * didn't take the edit: the box is unchanged and the caller has to set `text`.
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
  el.focus();
  el.setSelectionRange(start, old.length - same);
  const typed = text.slice(start, text.length - same);
  document.execCommand?.("insertText", false, typed);
  return el.value === text;
}

/** Whether an `input` event came from undo or redo and not from typing. */
export function isUndoOrRedo(event: Event): boolean {
  const { inputType } = event as InputEvent;
  return inputType === "historyUndo" || inputType === "historyRedo";
}
