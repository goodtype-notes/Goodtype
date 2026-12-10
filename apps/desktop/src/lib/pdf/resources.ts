import { translate } from "../i18n";
// PDF.js requests these by their original names, including its CSP-safe JS fallbacks.
// Licenses only for the decoders shipped here; the QuickJS scripting sandbox is not bundled.
const decoders = import.meta.glob<string>(
  "/node_modules/pdfjs-dist/wasm/{jbig2*,openjpeg*,qcms_bg.wasm,LICENSE_{,PDFJS_}{JBIG2,OPENJPEG,QCMS}}",
  { eager: true, exhaustive: true, query: "?url&no-inline", import: "default" },
);

const decoder = Object.entries(decoders).find(([path]) => path.endsWith("/jbig2.wasm"))?.[1];
if (!decoder) throw new Error(translate("pdf.theBundledPDFImageDecodersAreMissing"));

export const wasmUrl = new URL("./", new URL(decoder, import.meta.url)).href;
