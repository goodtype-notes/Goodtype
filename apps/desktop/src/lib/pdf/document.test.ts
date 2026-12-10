import { expect, it, vi } from "vitest";

const { getDocument, readPdfReference } = vi.hoisted(() => ({
  getDocument: vi.fn(() => ({ promise: Promise.resolve({ numPages: 15 }) })),
  readPdfReference: vi.fn(async () => new ArrayBuffer(4)),
}));
vi.mock("pdfjs-dist", () => ({ getDocument, GlobalWorkerOptions: {} }));
vi.mock("../ipc/notebook", () => ({ readPdfReference }));

import { pdfDocument, releasePdfDocuments } from "./document";
import { wasmUrl } from "./resources";
import tauriConfig from "../../../src-tauri/tauri.conf.json?raw";

it("supplies the local decoder directory when opening a shared PDF reference", async () => {
  await pdfDocument("notebook", "references/slides.pdf");
  await pdfDocument("notebook", "references/slides.pdf");

  expect(readPdfReference).toHaveBeenCalledTimes(1);
  expect(getDocument).toHaveBeenCalledExactlyOnceWith({
    data: new Uint8Array(4),
    wasmUrl,
  });
  expect(new URL(wasmUrl).pathname).toMatch(/\/(wasm|pdfjs)\/$/);
});

it("destroys only the released notebook's PDF documents and reloads on revisit", async () => {
  const destroy = vi.fn(async () => {});
  getDocument.mockReturnValue({ promise: Promise.resolve({ numPages: 15, loadingTask: { destroy } }) });
  await pdfDocument("released", "references/slides.pdf");
  const retained = await pdfDocument("retained", "references/slides.pdf");
  await releasePdfDocuments("released");
  expect(destroy).toHaveBeenCalledTimes(1);
  expect(await pdfDocument("retained", "references/slides.pdf")).toBe(retained);
  const reads = readPdfReference.mock.calls.length;
  await pdfDocument("released", "references/slides.pdf");
  expect(readPdfReference.mock.calls.length).toBe(reads + 1);
  await releasePdfDocuments("released");
  await releasePdfDocuments("retained");
});

it("lets the page fetch the bundled pdf.js decoders without opening eval or remote origins", () => {
  // Without cMapUrl/standardFontDataUrl pdf.js sets useWorkerFetch false, so the page fetches
  // jbig2.wasm and openjpeg.wasm for the worker; the worker compiles them under its own (empty) policy.
  const csp = JSON.parse(tauriConfig).app.security.csp;
  expect(csp).toBe(
    "default-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self' ipc: http://ipc.localhost; img-src 'self' asset: http://asset.localhost data: blob:",
  );
});
