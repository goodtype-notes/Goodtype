<script lang="ts">
  import SourceReferences from "./SourceReferences.svelte";
  import { t, formatNumber, renderMessage } from "../i18n";
  import type { HelperJob, CodexRunState, CodexToolEvent, CodexProblem } from "../ipc/helper";
  import { codexProblem } from "./codex";
  let { jobs = [], onCancelJob, canOpenSource, onOpenSource, state, text, tools, problem = null, onStop, onRetry, retryDisabled = false, stopping = false }:
    { jobs?:HelperJob[]; onCancelJob?:(id:string)=>Promise<void>; canOpenSource?:(pageId:string,objectId?:string)=>boolean; onOpenSource?:(pageId:string,objectId?:string)=>void; state: CodexRunState; text: string; tools: CodexToolEvent[]; problem?: CodexProblem | null;
      onStop: () => void; onRetry?: () => void; retryDisabled?: boolean; onClose?: () => void; stopping?: boolean } = $props();
  const active = $derived(!["done", "failed", "stopped"].includes(state));
  const steps = $derived(tools.filter((step, index) => !tools.slice(index + 1).some(next => next.server === step.server && next.tool === step.tool && next.phase !== "start" && step.phase === "start")));
</script>

<section aria-label={$t("codex.title")}>
  <div class="status-row"><p class:active role="status"><span class="dot"></span>{$t(`codex.${state}`)}</p>
    {#if active}<button type="button" disabled={stopping} onclick={onStop}>{$t("codex.stop")}</button>{/if}
  </div>
  {#if problem}<p role={problem.code === "connection_retrying" ? "status" : "alert"}>{renderMessage(codexProblem(problem), $t)}</p>{/if}
  {#if state === "failed" && problem?.code === "provider_unreachable" && onRetry}
    <div><button type="button" disabled={retryDisabled} onclick={onRetry}>{$t("codex.retry")}</button></div>
  {/if}
  {#if problem?.params.detail && ["provider_unreachable", "codex_crashed", "confinement_failed", "codex_version_unsupported", "codex_not_found"].includes(problem.code)}
    <details><summary>{$t("codex.details")}</summary><pre>{problem.params.detail}</pre></details>
  {/if}
  {#each jobs as job (job.id)}
    <div class="status-row"><p role="status">{$t("codex.jobProgress",{completed:formatNumber(job.completed),total:formatNumber(job.total)})} · {$t(`codex.job_${job.status}`)}</p>{#if job.status === "running"}<button type="button" onclick={()=>void onCancelJob?.(job.id)}>{$t("codex.cancelJob")}</button>{/if}</div>
  {/each}
  {#if text}<div class="transcript"><SourceReferences {text} canOpen={canOpenSource} onOpen={onOpenSource}/></div>{/if}
  {#if tools.length}
  <details class="activity">
  <summary>{$t("codex.activity", { count: steps.length })}{#if tools.some(step => step.phase === "error")} · {$t("codex.toolIssue")}{/if}</summary>
  <ol>
    {#each steps as step}
      <li class:external={step.external}>
        {$t("codex.tool", { server: step.server, tool: step.tool, phase: $t(`codex.phase_${step.phase}`) })}
        {#if step.external}<strong>{$t("codex.external")}</strong>{/if}
      </li>
    {/each}
  </ol>
  </details>
  {/if}
</section>

<style>
  section { display: grid; gap: 12px; margin-bottom: 16px; font-size: var(--text-md); }
  .status-row { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .status-row p { display: flex; align-items: center; gap: 7px; }
  .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--muted); }
  .active .dot { background: var(--blueprint-light); animation: working 1.2s ease-in-out infinite alternate; }
  @keyframes working { from { opacity: 1; } to { opacity: .35; } }
  p { margin: 0; font-size: var(--text-md); color: var(--muted); }
  [role="alert"] { color: var(--oxide-text); }
  details { color: var(--muted); font-size: var(--text-sm); }
  summary { cursor: pointer; border-radius: var(--radius); }
  summary:hover { color: var(--text); }
  summary:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  pre { white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .transcript { white-space: pre-wrap; overflow-wrap: anywhere; font-weight: 400; line-height: 1.6; user-select: text; }
  ol { margin: 0; padding-left: 20px; color: var(--muted); font-size: var(--text-sm); }
  li { padding: 4px; }
  .external { background: var(--wash); border-radius: var(--radius); }
  strong { display: block; font-weight: 600; }
  button { min-height: var(--control-dense); padding: 0 12px; background: var(--wash); color: var(--text); border: 0; border-radius: var(--radius); cursor: pointer; font: inherit; font-size: var(--text-md); font-weight: 400; }
  button:hover:not(:disabled) { background: var(--wash-strong); }
  button:disabled { cursor: not-allowed; opacity: var(--disabled); }
  @media (pointer: coarse) { button { min-height: var(--control-touch); } }
  @media (prefers-reduced-motion: reduce) { .active .dot { animation: none; } }
  button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
</style>
