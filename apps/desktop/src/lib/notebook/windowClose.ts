/** Native close is allowed only after settings and every notebook save have confirmed. */
export function createWindowCloseHandler(options: {
  saveSettings: () => Promise<boolean>;
  saveNotebook: () => Promise<boolean>;
  rememberPage: () => Promise<void>;
  destroy: () => Promise<void>;
  failed: (error: unknown) => void;
  /** Locks page input; the returned function unlocks it. */
  holdInput: () => () => void;
  /** True while an edit finished after the last save is not yet confirmed. */
  unsaved: () => boolean;
}) {
  let closing = false;
  return {
    get closing() { return closing; },
    async handle(event: { preventDefault(): void }, destroy = options.destroy) {
      event.preventDefault();
      if (closing) return;
      closing = true;
      // Input stops before the final save and stays stopped until destroy, so no stroke can
      // finish into a window that is about to go away.
      const release = options.holdInput();
      try {
        if (!(await options.saveSettings())) return;
        if (!(await options.saveNotebook())) return;
        await options.rememberPage();
        while (options.unsaved()) {
          if (!(await options.saveNotebook())) return;
        }
        // close() would re-enter the native event. Destroy only after all writes confirm.
        await destroy();
      } catch (error) {
        options.failed(error);
      } finally {
        release();
        closing = false;
      }
    },
  };
}
