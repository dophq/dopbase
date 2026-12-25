import { nextTick, onBeforeUnmount, onMounted, watch, type Ref } from "vue";

/** The open dialogs' panels, the one on top last. Only that one keeps Tab. */
const open: Array<Ref<HTMLElement | null>> = [];

const STOPS =
  "a[href], button, input, select, textarea, [contenteditable], [tabindex]";

/** Safari has `checkVisibility` since 17.4. Before that all count as shown. */
function isShown(element: HTMLElement): boolean {
  if (!("checkVisibility" in element)) return true;
  return element.checkVisibility({ visibilityProperty: true });
}

/** What Tab stops at inside a panel, in order. */
function tabStops(panel: HTMLElement): HTMLElement[] {
  const stops = Array.from(panel.querySelectorAll<HTMLElement>(STOPS)).filter(
    (element) =>
      element.tabIndex >= 0 &&
      !element.matches(":disabled") &&
      isShown(element),
  );
  // Tab stops once per group of radio buttons, at the picked one.
  return stops.filter(
    (element) =>
      !(element instanceof HTMLInputElement) ||
      element.type !== "radio" ||
      element.checked ||
      !stops.some(
        (other) =>
          other instanceof HTMLInputElement &&
          other.type === "radio" &&
          other.name === element.name &&
          other.checked,
      ),
  );
}

/** Nothing has the focus, or an element that is on its way out has it. */
function isFocusLost(panel: HTMLElement | null): boolean {
  const active = document.activeElement;
  return (
    !active || active === document.body || (panel?.contains(active) ?? false)
  );
}

/**
 * Keyboard focus for a dialog or sheet: it moves in when the panel opens, Tab
 * goes around inside, and it returns to what had it before once the panel
 * closes. An owner that puts the focus somewhere else on close keeps it there.
 */
export function useDialogFocus(
  panel: Ref<HTMLElement | null>,
  visible: Ref<boolean>,
): void {
  let opener: Element | null = null;

  function onKeydown(event: KeyboardEvent): void {
    const box = panel.value;
    if (event.key !== "Tab" || event.defaultPrevented) return;
    if (!box || open.at(-1)?.value !== box) return;
    const active = document.activeElement;
    const stops = tabStops(box);
    const first = stops[0] ?? box;
    const last = stops.at(-1) ?? box;
    const outside = isFocusLost(null);
    let next: HTMLElement | null = null;
    if (event.shiftKey && (outside || active === first || active === box))
      next = last;
    else if (!event.shiftKey && (outside || active === last)) next = first;
    if (!next) return;
    event.preventDefault();
    next.focus();
  }

  function moveIn(): void {
    const before = document.activeElement;
    open.push(panel);
    // On the window, so a menu open in the panel handles its own Tab first.
    window.addEventListener("keydown", onKeydown);
    requestAnimationFrame(() => {
      const box = panel.value;
      if (!box || !open.includes(panel)) return;
      // A menu that opened this dialog has given the focus back to its button
      // by now. The item that was picked is gone.
      const now = document.activeElement;
      opener = isFocusLost(box) ? before : now;
      (
        box.querySelector<HTMLElement>("[autofocus]:not([disabled])") ?? box
      ).focus();
    });
  }

  async function moveOut(): Promise<void> {
    const box = panel.value;
    const target = opener;
    opener = null;
    const at = open.indexOf(panel);
    if (at < 0) return;
    open.splice(at, 1);
    window.removeEventListener("keydown", onKeydown);
    await nextTick();
    if (!isFocusLost(box)) return;
    if (target instanceof HTMLElement && target.isConnected)
      target.focus({ preventScroll: true });
    // The opener can be gone or disabled. A dialog below still needs the focus.
    if (isFocusLost(box)) open.at(-1)?.value?.focus({ preventScroll: true });
  }

  watch(visible, (isOpen) => void (isOpen ? moveIn() : moveOut()));
  onMounted(() => {
    if (visible.value) moveIn();
  });
  onBeforeUnmount(() => void moveOut());
}
