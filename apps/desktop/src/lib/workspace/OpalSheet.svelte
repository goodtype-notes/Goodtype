<script lang="ts">
  import { dismissable } from "./dismiss";
  import { onMount } from "svelte";
  import { opalDisplayTitle, opalDismiss, opalProposals, opalError, opalLinkedNotebook, listenOpalProposal, listenOpalError, type OpalProposal, type OpalCourses } from "../ipc/opal";
  import { t, notice, renderMessage, type UiText } from "../i18n";

  let {current, courses, onInsert}: {current: string; courses: OpalCourses; onInsert: (id:string,target:string,course:string,title:string,remember:boolean)=>Promise<void>} = $props();
  type Proposal = OpalProposal;
  let proposal = $state<Proposal>();
  let error = $state<UiText>();
  let target = $state("new");
  let linked = $state("");
  let remember = $state(false);
  let busy = $state(false);
  let panel = $state<HTMLElement>();
  $effect(() => { panel?.querySelector<HTMLElement>("button:not(:disabled)")?.focus(); });
  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter" && (event.target as HTMLElement).tagName !== "BUTTON" && proposal?.status === "ready" && !busy) { event.preventDefault(); void insert(); }
    if (event.key !== "Tab" || !panel) return;
    const stops = [...panel.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    const first = stops[0], last = stops[stops.length - 1];
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
  }
  function failed(raw: unknown) {
    const [key, folder] = (raw instanceof Error ? raw.message : String(raw)).split("|");
    const known = ["noLibrary","invalid","version","missing","timeout","pdf","large","expired","disabled","foreign","busy"] as const;
    const name = known.find(name => key === `opal.${name}`);
    error = name ? notice(`opal.${name}`, {folder: folder ?? proposal?.folder ?? ""}) : notice("opal.error",{error:String(raw)});
  }
  async function receive(next: Proposal) {
    if (proposal?.id === next.id) { proposal = next; if (next.error) failed(next.error); return; }
    if (proposal && proposal.status !== "failed" && proposal.id !== next.id) return;
    proposal = next; error = undefined; remember = false; linked = "";
    const candidate = courses[next.link.course];
    if (candidate) { try { linked = await opalLinkedNotebook(next.link.course) ?? ""; } catch { linked = ""; } }
    target = linked || current || "new";
    if (next.error) failed(next.error);
  }
  async function nextProposal() {
    const pending = await opalProposals();
    const next = pending.find(p => p.status !== "failed") ?? pending[0];
    if (next) await receive(next);
  }
  async function dismiss() {
    const id = proposal?.id;
    proposal = undefined; error = undefined;
    if (id) await opalDismiss(id);
    await nextProposal();
  }
  async function insert() {
    if (!proposal) return;
    busy = true; error = undefined;
    try { await onInsert(proposal.id,target,proposal.link.course,proposal.link.courseTitle,remember); await opalDismiss(proposal.id); proposal = undefined; await nextProposal(); }
    catch (e) { failed(e); } finally { busy = false; }
  }
  onMount(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const events = [listenOpalProposal(next => { void receive(next); }),listenOpalError(failed)];
    void Promise.all(events).then(async () => { const all = await opalProposals(); const next = all.find(p => p.status !== "failed") ?? all[0]; if (next) await receive(next); const error = await opalError(); if (error) failed(error); });
    return () => { for (const event of events) void event.then(stop => stop()); };
  });
</script>
{#if proposal || error}
  <div bind:this={panel} use:dismissable={{onClose: () => { if (!busy) void dismiss(); }, swallow:true}} class="add-page-panel" role="dialog" aria-modal="true" aria-label={$t("opal.confirm")} tabindex="-1" onkeydown={keydown}>
    <header><strong>{opalDisplayTitle(proposal?.link.title ?? "") || $t("opal.file")}</strong></header>
    <div class="body">
      {#if proposal}
        <p>{proposal.link.courseTitle || proposal.link.course}</p>
        <p>{proposal.link.category ? $t(`opal.${proposal.link.category}`) : ""} {proposal.link.item ?? ""}</p>
        <p role="status">{proposal.status === "waiting" ? $t("opal.waiting") : proposal.status === "failed" ? "" : $t("opal.ready")}</p>
        <div class="chips">
          {#if linked}<button class:active={target===linked} onclick={() => target=linked}>{$t("opal.linked")}</button>{/if}
          {#if current}<button class:active={target===current} onclick={() => target=current}>{$t("opal.current")}</button>{/if}
          <button class:active={target==="new"} onclick={() => target="new"}>{$t("opal.new")}</button>
          <button aria-pressed={remember} class:active={remember} onclick={() => remember=!remember}>{$t("opal.remember")}</button>
        </div>
      {/if}
      {#if error}<p role="alert">{renderMessage(error,$t)}</p>{/if}
    </div>
    <footer><button disabled={busy} onclick={dismiss}>{$t("opal.cancel")}</button><button class="primary" disabled={busy || !proposal || proposal.status!=="ready"} onclick={() => void insert()}>{$t("opal.confirm")}</button></footer>
  </div>
{/if}
<style>
  .add-page-panel { position:fixed; z-index:60; top:50%; left:50%; display:flex; width:min(520px,calc(100vw - 32px)); flex-direction:column; border:1px solid var(--edge); border-radius:var(--radius-lg); background:var(--panel); box-shadow:var(--shadow-modal); color:var(--text); overflow:hidden; transform:translate(-50%,-50%); animation:panel-in var(--enter) ease-out; }
  @keyframes panel-in { from {opacity:0;transform:translate(-50%,calc(-50% + 4px));} }
  header {display:flex;align-items:center;padding:12px 12px 12px 20px;border-bottom:1px solid var(--edge-soft);gap:16px;}
  strong {font-size:var(--text-lg);font-weight:600;}
  .body {padding:20px;overflow-wrap:anywhere;}
  .chips {display:flex;flex-wrap:wrap;gap:8px;}
  button {min-height:var(--control);padding-inline:12px;border:0;background:var(--wash);color:var(--text);border-radius:var(--radius);font:inherit;cursor:pointer;}
  button:hover:enabled {background:var(--wash-strong);}
  button.active {background:var(--accent-fill);box-shadow:inset 0 0 0 1px var(--accent-edge);color:var(--text);font-weight:600;}
  button:focus-visible {outline:2px solid var(--blueprint-light);outline-offset:2px;}
  button:disabled {opacity:var(--disabled);cursor:default;}
  footer {display:flex;justify-content:flex-end;gap:8px;padding:12px 20px;border-top:1px solid var(--edge-soft);}
  button.primary:hover:enabled {background:var(--blueprint-hover);}
  button.primary {background:var(--blueprint);color:var(--on-accent);font-size:var(--text-md);font-weight:600;}
</style>
