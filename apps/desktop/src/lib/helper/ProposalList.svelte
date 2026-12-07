<script lang="ts">
  import ProposalCard from "./ProposalCard.svelte";
  import { quickApplicable } from "./proposal";
  import { helperDismissProposal, type Proposal } from "../ipc/helper";
  import { t } from "../i18n";
  type Props = {
    items: Proposal[]; proposals: Proposal[]; pages: { id: string; number?: number; title?: string }[];
    open: string | null; root: string; requestBusy?: boolean;
    onOpen: (id: string | null) => void; onApply: (proposal: Proposal) => Promise<void>; onUpdate: (proposal: Proposal) => void;
    onGoTo: (proposal: Proposal) => void; onRequestChange?: (proposal: Proposal, text: string) => Promise<void>;
  };
  let { items, proposals, pages, open, root, requestBusy = false, onOpen, onApply, onUpdate, onGoTo, onRequestChange }: Props = $props();
  let busy = $state<string | null>(null);
  const live = (p: Proposal) => ["pending", "stale", "change_requested"].includes(p.status);
  const pageLabel = (p: Proposal) => {
    const index = pages.findIndex(page => page.id === p.pageId);
    return index >= 0 ? $t("proposal.pageShort", { page: pages[index].number ?? index + 1 }) : "";
  };
  const title = (p: Proposal) => p.newPage?.title || p.preset?.name || p.summary || $t("proposal.suggestedChange");
  const quick = $derived(items.filter(p => quickApplicable(p) && root === p.root));
  /** Applies each simple proposal in turn, each its own undo step; the first failure opens its review. */
  async function applyAll() {
    busy = "all";
    try { for (const p of quick) { try { await onApply(p); } catch { onOpen(p.id); break; } } } finally { busy = null; }
  }
  async function act(p: Proposal, action: () => Promise<unknown>) {
    busy = p.id;
    try { await action(); } catch { onOpen(p.id); } finally { busy = null; }
  }
</script>

{#if quick.length > 1}<div class="all"><button type="button" class="primary" disabled={busy !== null} onclick={applyAll}>{$t("proposal.applyAll", { count: quick.length })}</button></div>{/if}
{#each items as p (p.id)}
  {#if open === p.id && live(p)}
    {#key p.id + p.version}<ProposalCard {proposals} {pages} proposal={p} {onGoTo} onInsert={onApply} onClose={() => onOpen(null)} {onUpdate} {onRequestChange} {requestBusy} away={root !== p.root} />{/key}
  {:else if live(p)}
    <div class="row" class:stale={p.status === "stale"} data-preserve-selection>
      <div class="text">
        <span class="title">{title(p)}</span>
        <span class="meta">{#if pageLabel(p)}<button type="button" class="link" onclick={() => onGoTo(p)}>{pageLabel(p)}</button>{/if}{#if p.status === "stale"}<span>{$t("proposal.staleShort")}</span>{/if}</span>
      </div>
      <div class="actions">
        {#if quickApplicable(p) && root === p.root}<button type="button" class="primary" disabled={busy !== null} onclick={() => act(p, () => onApply(p))}>{$t("proposal.applyShort")}</button>{/if}
        <button type="button" disabled={busy !== null} onclick={() => onOpen(p.id)}>{$t("proposal.reviewShort")}</button>
        <button type="button" class="icon" disabled={busy !== null} aria-label={$t("proposal.dismiss")} title={$t("proposal.dismiss")} onclick={() => act(p, () => helperDismissProposal(p.id))}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m6 6 12 12M18 6 6 18" /></svg></button>
      </div>
    </div>
  {:else if p.status === "inserted" || p.status === "installed" || p.status === "already_installed"}
    <p class="receipt"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 5 5 9-10" /></svg>{$t("proposal.receiptApplied", { summary: title(p) })}</p>
  {:else if p.status === "dismissed"}
    <p class="receipt muted">{$t("proposal.receiptDismissed", { summary: title(p) })}</p>
  {/if}
{/each}

<style>
  .all { display: flex; justify-content: flex-end; margin: 0 0 8px; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 0 0 12px; padding: 8px 8px 8px 12px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--panel); }
  .row.stale { border-style: dashed; }
  .text { display: grid; flex: 1 1 160px; min-width: 0; gap: 2px; }
  .title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
  .meta { display: flex; gap: 8px; color: var(--muted); font-size: var(--text-sm); }
  .actions { display: flex; flex: none; gap: 4px; margin-left: auto; }
  button { min-height: var(--control-dense); padding: 0 10px; border: 1px solid var(--edge); border-radius: var(--radius); background: transparent; color: var(--text); font: inherit; font-size: var(--text-sm); cursor: pointer; }
  button:hover:not(:disabled) { background: var(--wash); border-color: var(--edge-strong); }
  button:disabled { opacity: var(--disabled); cursor: default; }
  button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  .primary { border-color: transparent; background: var(--blueprint); color: var(--on-accent); font-weight: 600; }
  .primary:hover:not(:disabled) { background: var(--blueprint-hover); border-color: transparent; }
  .icon { display: grid; width: var(--control-dense); padding: 0; place-items: center; color: var(--muted); }
  .link { min-height: 0; padding: 0; border: 0; color: var(--blueprint-light); text-decoration: underline; }
  .link:hover:not(:disabled) { background: transparent; }
  svg { width: var(--icon-dense); height: var(--icon-dense); fill: none; stroke: currentColor; stroke-width: var(--stroke-dense); stroke-linecap: round; stroke-linejoin: round; }
  .receipt { display: flex; align-items: center; gap: 6px; margin: 0 0 12px; color: var(--sage-text); font-size: var(--text-sm); }
  .receipt.muted { color: var(--muted); }
  @media (pointer: coarse) { button { min-height: var(--control-touch); } .icon { width: var(--control-touch); } }
</style>
