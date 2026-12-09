export type NotebookFailureCode = "external_change" | "revision_conflict" | "recovery_limit" | "operation_failed";

/** Stable Rust codes decide recovery behavior. External diagnostic prose is never inspected. */
export function notebookFailureCode(error: unknown): NotebookFailureCode {
  if (error && typeof error === "object" && "code" in error) {
    const code = error.code;
    if (code === "external_change" || code === "revision_conflict" || code === "recovery_limit") return code;
  }
  return "operation_failed";
}

export function errorDetails(error: unknown): string {
  if (error && typeof error === "object" && "details" in error && typeof error.details === "string") return error.details;
  return error instanceof Error ? error.message : String(error);
}

/** The refusal text of a command error, for matching known refusals. Rust wraps host refusals raised
 * under the notebook lock as "invalid notebook: <code>", so that prefix is stripped. */
export function errorReason(error: unknown): string {
  const reason = error && typeof error === "object" && "message" in error && typeof error.message === "string"
    ? error.message
    : errorDetails(error);
  return reason.replace(/^invalid notebook: /, "");
}
