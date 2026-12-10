import { cellProblemKeys, helperCodexRun } from "../ipc/helper";
import type { Assistant, CodexProblem, CodexRunRequest } from "../ipc/helper";
import { get } from "svelte/store";
import { codexStatus } from "./state";
import { notice } from "../i18n";
import { DEFAULT_SETTINGS } from "../settings";

export const PROMPT_LIMIT = 4000;
export function canSend(prompt: string, busy = false) {
  return !busy && prompt.trim().length > 0 && prompt.length <= PROMPT_LIMIT;
}
export function composerKey(event: Pick<KeyboardEvent, "key" | "shiftKey" | "isComposing" | "preventDefault" | "stopPropagation">, send: () => void, close: () => void) {
  if (event.isComposing) return;
  if (event.key === "Escape") {
    event.preventDefault(); event.stopPropagation(); close();
  } else if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault(); event.stopPropagation(); send();
  }
}
/** Product and vendor names for UI text; not translated. */
export function assistantNames(assistant: Assistant = get(codexStatus)?.assistant ?? "codex") {
  return assistant === "claude" ? { assistant: "Claude Code", vendor: "Anthropic" } : { assistant: "Codex", vendor: "OpenAI" };
}
const codes = ["codex_not_found", "codex_version_unsupported", "codex_signed_out", "codex_not_chatgpt", "claude_not_found", "claude_version_unsupported", "claude_signed_out", "confinement_failed", "codex_crashed", "run_busy", "conversation_ended", "share_required", "helper_unavailable", "model_unavailable", "provider_unreachable", "connection_retrying", "invalid_usage_override"] as const;
/** Rust ends the conversation on Stop and on a failed run. A send that still names it starts a new one, once. */
export async function startRun(request: CodexRunRequest) {
  try { return await helperCodexRun(request); }
  catch (problem) {
    if (request.conversationId && (problem as CodexProblem | null)?.code === "conversation_ended") return helperCodexRun({ ...request, conversationId: null });
    throw problem;
  }
}
export function codexProblem(problem: CodexProblem | unknown) {
  const value = typeof problem === "object" && problem !== null && "code" in problem ? problem as CodexProblem : null;
  if (value && value.code in cellProblemKeys) return notice(cellProblemKeys[value.code as keyof typeof cellProblemKeys]);
  if (value?.code === "attachment_limit") {
    return notice("codex.attachmentLimit", { count: Number(value.params?.count ?? DEFAULT_SETTINGS.aiHelper.pageLimit) });
  }
  const contextCodes = {
    invalid_context_intent: "intentInvalid", invalid_selection: "selectionChanged",
    selection_changed: "selectionChanged", selection_too_large: "selectionTooLarge", selection_crop_invalid: "selectionCropInvalid",
    context_root_denied: "contextDenied", context_page_unavailable: "pageUnavailable",
    computational_context_unavailable: "calculationUnavailable", context_dependencies_unavailable: "contextUnavailable",
    context_limit: "contextLimit", context_unavailable: "contextUnavailable", context_changed: "notebookChanged",
    presets_not_supported: "presetsUnavailable", stale_request: "requestExpired",
  } as const;
  if (value && value.code in contextCodes) {
    const key = contextCodes[value.code as keyof typeof contextCodes];
    return key === "calculationUnavailable" ? notice("helper.calculationUnavailable") : notice(`codex.${key}`, value.params);
  }
  const code = codes.find(code => code === value?.code) ?? "codex_crashed";
  return notice(`codex.${code}`, { ...assistantNames(), ...value?.params });
}
export function withMcpServer(servers: string[], name: string, allowed: boolean) {
  return allowed ? [...new Set([...servers, name])] : servers.filter(server => server !== name);
}

/** Page IDs the prompt names as `@12`, `@p12`, `@page 12` or `@Seite 12`, in order and without duplicates. */
export function mentionedPages(prompt: string, pages: readonly { id: string; number: number }[]): string[] {
  const ids: string[] = [];
  for (const match of prompt.matchAll(/(?:^|[\s(])@(?:(?:page|seite|p|s)\.?\s?)?(\d{1,4})\b/gi)) {
    const id = pages.find(page => page.number === Number(match[1]))?.id;
    if (id && !ids.includes(id)) ids.push(id);
  }
  return ids;
}

/** `@12` in the prompt attaches page 12. Null when the mentions would exceed the page limit: the send is refused, never trimmed. */
export function pagesForPrompt(prompt: string, pages: Parameters<typeof mentionedPages>[1], selected: string[], pageLimit: number): string[] | null {
  const mentioned = mentionedPages(prompt, pages).filter(id => !selected.includes(id));
  if (selected.length + mentioned.length > pageLimit) return null;
  return mentioned.length ? [...selected, ...mentioned] : selected;
}
