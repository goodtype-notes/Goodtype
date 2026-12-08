import { errorDetails } from "../ipc/errors";

type Prompt = { wrong: boolean; answer: (password: string | null) => void };

/** The password question currently on screen, answered by `PdfPasswordDialog`. */
export const pdfPrompt = $state<{ current?: Prompt }>({});

function ask(wrong: boolean): Promise<string | null> {
  return new Promise((resolve) => {
    pdfPrompt.current = {
      wrong,
      answer: (password) => {
        pdfPrompt.current = undefined;
        resolve(password);
      },
    };
  });
}

/**
 * Run `open`, and while Rust reports a protected PDF, ask for the password and retry with `unlock`.
 * Resolves `undefined` when the writer cancels. The password is never kept.
 */
export async function withPdfPassword<T>(
  open: () => Promise<T>,
  unlock: (password: string) => Promise<T>,
): Promise<T | undefined> {
  let attempt = open;
  for (;;) {
    try {
      return await attempt();
    } catch (error) {
      const code = errorDetails(error);
      if (code !== "pdf.passwordRequired" && code !== "pdf.wrongPassword") throw error;
      const password = await ask(code === "pdf.wrongPassword");
      if (password === null) return undefined;
      attempt = () => unlock(password);
    }
  }
}
