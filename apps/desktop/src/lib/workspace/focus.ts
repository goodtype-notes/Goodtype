const FOCUSABLE = [
  "button:not(:disabled)",
  "input:not(:disabled)",
  "select:not(:disabled)",
  "textarea:not(:disabled)",
  "a[href]",
  "details > summary:first-of-type",
  '[tabindex]:not([tabindex="-1"])',
].join(",");

/** Keep keyboard focus inside a modal and return it to the control that opened the modal. */
export function focusTrap(node: HTMLElement, trigger?: HTMLElement) {
  const active = document.activeElement;
  const opener = trigger ?? (active instanceof HTMLElement && !node.contains(active) ? active : null);
  // Keyboard focus belongs inside an open modal, or Escape and Tab go nowhere. A modal that focuses
  // its own field or a safe default button has done so by the next frame.
  const initialFocus = requestAnimationFrame(() => {
    if (!node.contains(document.activeElement)) node.focus();
  });

  const keydown = (event: KeyboardEvent) => {
    if (event.key !== "Tab") return;
    const focusable = [...node.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
      (element) => element.tabIndex >= 0 && !element.matches(":disabled") &&
        !element.closest("[inert]") && element.getClientRects().length > 0,
    );
    if (focusable.length === 0) {
      event.preventDefault();
      node.focus();
      return;
    }
    const first = focusable[0];
    const last = focusable.at(-1);
    if (event.shiftKey && (document.activeElement === first || document.activeElement === node)) {
      event.preventDefault();
      last?.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first?.focus();
    }
  };

  node.addEventListener("keydown", keydown);
  return {
    destroy() {
      cancelAnimationFrame(initialFocus);
      node.removeEventListener("keydown", keydown);
      if (opener) requestAnimationFrame(() => {
        const modal = document.activeElement?.closest('[aria-modal="true"]');
        if (opener.isConnected && (!modal || modal.contains(opener))) opener.focus();
      });
    },
  };
}

/** Leave Enter on interactive controls to the browser. */
export function isSheetCommitKey(event: KeyboardEvent): boolean {
  return event.key === "Enter" && !event.defaultPrevented &&
    !(event.target as Element | null)?.closest("button, select, a[href], summary, textarea, [contenteditable=true]");
}
