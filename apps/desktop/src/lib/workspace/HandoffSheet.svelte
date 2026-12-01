<script lang="ts">
  import { onMount } from "svelte";
  import { dismissable } from "./dismiss";
  import { t, locale, formatNumber, notice, renderMessage, type UiText } from "../i18n";
  import { handoffRetry, handoffDisplayTitle, sourceText, handoffDismiss, handoffProposals, handoffError, handoffLinkedNotebook, handoffState, listenHandoffProposal, listenHandoffError, type HandoffProposal } from "../ipc/handoff";
  let { current, currentTitle, onInsert }: {current:string;currentTitle:string;onInsert:(id:string,target:string,group:string,title:string,remember:boolean)=>Promise<void>} = $props();
  let proposal = $state<HandoffProposal>();
  let error = $state<UiText>();
  let target = $state("new"), linked = $state(""), linkedTitle = $state("");
  let remember = $state(false), busy = $state(false);
  let panel = $state<HTMLElement>();
  const title = $derived(handoffDisplayTitle(proposal?.link.title ?? "") || $t("handoff.file"));
  const groupTitle = $derived(proposal?.link.groupTitle || proposal?.link.group || "");
  const notebookTitle = $derived(target === "new" ? groupTitle : target === current ? currentTitle : linkedTitle);
  const detail = $derived(proposal?.link.details.map(([label,n]) => sourceText(proposal!.source,label,$locale) + (n === null ? "" : ` ${formatNumber(n)}`)).join(" \u00b7 ") ?? "");
  $effect(() => { proposal?.status; panel?.querySelector<HTMLElement>(".add:not(:disabled), button")?.focus(); });
  function failed(raw:unknown) {
    const [key,folder] = (raw instanceof Error ? raw.message : String(raw)).split("|");
    const known = ["pdfUnreadable","openFailed","importFailed","rememberFailed","noLibrary","invalid","version","noOwner","missing","timeout","pdf","large","expired","foreign","busy"] as const;
    const name = known.find(name => key === `handoff.${name}`);
    error = name ? notice(`handoff.${name}`,{folder:folder ?? proposal?.folder ?? ""}) : notice("handoff.error",{error:String(raw)});
  }
  async function receive(next:HandoffProposal) {
    if (proposal?.id === next.id) { proposal = next; if (next.error) failed(next.error); return; }
    if (proposal && proposal.status !== "failed") return;
    proposal = next; error = undefined; remember = false; linked = "";
    try {
      linked = await handoffLinkedNotebook(next.source.addonId,next.link.group) ?? "";
      const state = await handoffState(next.source.addonId);
      linkedTitle = state.targets[next.link.group]?.notebookTitle ?? linked.split(/[\\/]/).pop() ?? "";
    } catch { linked = ""; }
    if (proposal?.id !== next.id) return;
    target = linked || current || "new";
    if (next.error) failed(next.error);
  }
  async function nextProposal() {
    const all = await handoffProposals();
    const next = all.find(p => p.status !== "failed") ?? all[0];
    if (next) await receive(next);
  }
  async function dismiss() {
    const id = proposal?.id; proposal = undefined; error = undefined;
    if (id) await handoffDismiss(id);
    await nextProposal();
  }
  async function retry() {
    if (!proposal || busy) return;
    const id = proposal.id; proposal = undefined; error = undefined; busy = true;
    try {await handoffRetry(id);} catch(error) {failed(error);} finally {busy=false;}
  }
  async function insert() {
    if (!proposal || proposal.status !== "ready" || busy) return;
    busy = true; error = undefined;
    try {
      await onInsert(proposal.id,target,proposal.link.group,proposal.link.groupTitle,remember);
      await handoffDismiss(proposal.id); proposal = undefined; await nextProposal();
    } catch(error) { failed(error); } finally { busy = false; }
  }
  function keydown(event:KeyboardEvent) {
    if (event.key === "Enter" && (event.target as HTMLElement).tagName !== "BUTTON") { event.preventDefault(); void insert(); }
    if (event.key !== "Tab" || !panel) return;
    const stops = [...panel.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    const first = stops[0], last = stops[stops.length-1];
    if (event.shiftKey && document.activeElement === first) {event.preventDefault();last?.focus();}
    else if (!event.shiftKey && document.activeElement === last) {event.preventDefault();first?.focus();}
  }
  onMount(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const events = [listenHandoffProposal(p => {void receive(p);}),listenHandoffError(failed)];
    void Promise.all(events).then(async () => {await nextProposal(); const error = await handoffError(); if(error) failed(error);}).catch(failed);
    return () => { for(const event of events) void event.then(stop=>stop()); };
  });
</script>
{#if proposal || error}
<div bind:this={panel} use:dismissable={{onClose:()=>{if(!busy) void dismiss();},swallow:true}} class="add-page-panel" role="dialog" aria-modal="true" aria-label={$t("handoff.confirm")} tabindex="-1" onkeydown={keydown}>
  <header><div class="subject"><strong>{proposal ? sourceText(proposal.source,proposal.source.declaration.label,$locale) : $t("handoff.confirm")}</strong>
    <span class="destination" aria-live="polite">{$t("handoff.destination",{title,notebook:notebookTitle})}</span>
  </div><button class="close" disabled={busy} onclick={()=>void dismiss()} aria-label={$t("handoff.cancel")}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg></button></header>
  <div class="body">
    {#if proposal}
      <h2>{title}</h2><p>{groupTitle}</p>{#if detail}<p>{detail}</p>{/if}
      <p role="status">{proposal.status === "waiting" ? $t("handoff.waiting") : proposal.status === "ready" ? $t("handoff.ready") : ""}</p>
      <div class="field"><span class="field-label">{$t("handoff.target")}</span><div class="chips" role="group" aria-label={$t("handoff.target")}>
        {#if linked}<button class="chip" class:on={target===linked} disabled={busy} onclick={()=>target=linked}>{$t("handoff.linked")}</button>{/if}
        {#if current}<button class="chip" class:on={target===current} disabled={busy} onclick={()=>target=current}>{$t("handoff.current")}</button>{/if}
        <button class="chip" class:on={target==="new"} disabled={busy} onclick={()=>target="new"}>{$t("handoff.new")}</button>
      </div></div>
      <div class="field"><span class="field-label">{$t("handoff.group")}</span><button class="chip" aria-pressed={remember} class:on={remember} disabled={busy} onclick={()=>remember=!remember}>{$t("handoff.remember")}</button></div>
    {/if}
    {#if error}<p role="alert" class="problem">{renderMessage(error,$t)}</p>{/if}
  </div>
  <footer><span>{$t("handoff.keyHints")}</span><div class="actions"><button class="chip" disabled={busy} onclick={()=>void dismiss()}>{$t("handoff.cancel")}</button><button class="add" disabled={busy || !proposal || proposal.status==="waiting"} onclick={()=>void (proposal?.status === "failed" ? retry() : insert())}>{$t(proposal?.status === "failed" ? "handoff.retry" : "handoff.confirm")}</button></div></footer>
</div>
{/if}
<style>
  .add-page-panel {
    position: fixed;
    z-index: 50;
    top: 50%;
    left: 50%;
    display: flex;
    width: min(1040px, calc(100vw - 32px));
    flex-direction: column;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    box-shadow: var(--shadow-modal);
    color: var(--text);
    overflow: hidden;
    transform: translate(-50%, -50%);
    animation: panel-in var(--enter) ease-out;
  }

  @keyframes panel-in {
    from { opacity: 0; transform: translate(-50%, calc(-50% + 4px)); }
  }

  header {
    display: flex;
    flex: none;
    align-items: center;
    padding: 12px 12px 12px 20px;
    border-bottom: 1px solid var(--edge-soft);
    gap: 16px;
  }

  .subject { min-width: 0; flex: 1; }
  .subject strong { display: block; font-size: var(--text-lg); font-weight: 600; line-height: 1.25; }

  .destination {
    display: block;
    margin-top: 4px;
    color: var(--muted);
    font-size: var(--text-sm);
    line-height: 1.4;
  }

  .close {
    display: grid;
    width: var(--control);
    height: var(--control);
    flex: none;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    place-items: center;
    transition: background var(--fast) ease, color var(--fast) ease;
  }

  .close:hover { background: var(--wash); color: var(--text); }

  .close svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-width: var(--stroke-dense);
  }

  .chip {
    display: flex;
    min-height: var(--control);
    flex: 1 1 auto;
    align-items: center;
    justify-content: center;
    padding: 4px 12px;
    border: 0;
    border-radius: var(--radius);
    background: var(--wash);
    color: var(--muted);
    font: inherit;
    font-size: var(--text-md);
    line-height: 1.25;
    text-align: center;
    cursor: pointer;
    gap: 8px;
    transition: background var(--fast) ease, color var(--fast) ease;
  }

  .chip:hover:enabled { background: var(--wash-strong); color: var(--text); }
  .chip:disabled { opacity: var(--disabled); cursor: default; }

  .chip.on,
  .chip.on:hover:enabled {
    background: var(--accent-fill);
    box-shadow: inset 0 0 0 1px var(--accent-edge);
    color: var(--text);
    font-weight: 600;
  }

  .add {
    height: var(--control);
    border: 0;
    border-radius: var(--radius);
    background: var(--blueprint);
    color: var(--on-accent);
    font: inherit;
    font-size: var(--text-md);
    font-weight: 600;
    cursor: pointer;
    transition: background var(--fast) ease;
  }

  .add:hover:enabled { background: var(--blueprint-hover); }
  .add:disabled { opacity: var(--disabled); cursor: default; }

  footer {
    display: flex;
    min-height: 36px;
    flex: none;
    align-items: center;
    justify-content: space-between;
    padding: 8px 20px;
    border-top: 1px solid var(--edge-soft);
    background: var(--surround);
    color: var(--quiet);
    font-size: var(--text-sm);
    line-height: 1.4;
    gap: 16px;
  }


  .add-page-panel { width:min(600px,calc(100vw - 32px)); z-index:60; }
  .body { padding:20px; overflow-wrap:anywhere; }
  h2 { margin:0; font-size:var(--text-lg); }
  .field { display:grid; gap:8px; margin-top:16px; }
  .field-label { color:var(--muted); font-size:var(--text-sm); font-weight:600; }
  .chips,.actions { display:flex; gap:8px; flex-wrap:wrap; }
  .add { padding-inline:20px; }
  .problem { color:var(--oxide-text); }
  button:focus-visible { outline:2px solid var(--blueprint-light); outline-offset:2px; }
</style>
