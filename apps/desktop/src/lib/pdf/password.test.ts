import { describe, expect, it, vi } from "vitest";
import { pdfPrompt, withPdfPassword } from "./password.svelte";

const answer = async (password: string | null) => {
  await vi.waitFor(() => expect(pdfPrompt.current).toBeDefined());
  const { wrong, answer } = pdfPrompt.current!;
  answer(password);
  return wrong;
};

describe("withPdfPassword", () => {
  it("retries until the password fits", async () => {
    const unlock = vi.fn(async (password: string) => {
      if (password !== "right") throw { code: "operation_failed", details: "pdf.wrongPassword" };
      return "references/a.pdf";
    });
    const result = withPdfPassword<string>(() => Promise.reject("pdf.passwordRequired"), unlock);

    expect(await answer("guess")).toBe(false);
    await vi.waitFor(() => expect(unlock).toHaveBeenCalledWith("guess"));
    expect(await answer("right")).toBe(true);

    expect(await result).toBe("references/a.pdf");
    expect(pdfPrompt.current).toBeUndefined();
  });

  it("stops on cancel and passes other failures through", async () => {
    const unlock = vi.fn();
    const result = withPdfPassword(() => Promise.reject("pdf.passwordRequired"), unlock);
    await answer(null);
    expect(await result).toBeUndefined();
    expect(unlock).not.toHaveBeenCalled();

    await expect(withPdfPassword(() => Promise.reject("disk full"), unlock)).rejects.toBe("disk full");
  });
});
