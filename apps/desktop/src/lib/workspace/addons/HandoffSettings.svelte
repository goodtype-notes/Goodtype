<script lang="ts">
  import { errorReason } from "../../ipc/errors";
  import { t, locale, notice, renderMessage, type UiText } from "../../i18n";
  import { sourceText, handoffSources, type HandoffSource, handoffState, handoffResetFolder, handoffForget, handoffPickFolder, handoffRegistrationStatus, type HandoffState } from "../../ipc/handoff";
  let {addonId,folder,enabled}:{addonId:string;folder:string;enabled:boolean} = $props();
  let preferences = $state<HandoffState>({folder:null,targets:{}});
  let source = $state<HandoffSource>();
  let problem = $state<UiText>();
  let busy = $state(false);
  async function refresh() { source = (await handoffSources()).find(s=>s.addonId===addonId); preferences = await handoffState(addonId); const error = await handoffRegistrationStatus(); problem = error ? notice(error === "handoff.foreign" ? "handoff.foreign" : "handoff.error",{error}) : undefined; }
  async function run(action:()=>Promise<unknown>) { busy=true; try {await action();await refresh();} catch(error) {const reason=errorReason(error);problem=reason==="handoff.localFolder"?notice("handoff.localFolder"):notice("handoff.error",{error:reason});} finally {busy=false;} }
  async function pick() { await handoffPickFolder(addonId,$locale); }
  // The store replaces its addon list every 650 ms; reload only when these values change, and
  // keep the buttons enabled while doing so.
  const inputs = $derived(`${addonId}\n${enabled}\n${folder}`);
  $effect(()=>{inputs;if("__TAURI_INTERNALS__" in window) void refresh().catch(error=>{problem=notice("handoff.error",{error:errorReason(error)});});});
</script>
<section aria-label={$t("handoff.folder")}>
  <div class="row"><div class="copy"><h3>{$t("handoff.folder")}</h3><span class="hint">{preferences.folder ?? $t("handoff.defaultFolder",{folder})}</span></div><button disabled={busy} onclick={()=>void run(pick)}>{$t("handoff.pickFolder")}</button></div>
  <div class="row"><span class="hint">{$t("handoff.defaultFolder",{folder})}</span><button disabled={busy || !preferences.folder} onclick={()=>void run(()=>handoffResetFolder(addonId))}>{$t("handoff.resetFolder")}</button></div>
  <h3>{$t("handoff.targets")}</h3>
  {#each Object.entries(preferences.targets) as [group,target]}
    <div class="row"><div class="copy"><strong>{target.groupTitle || target.group || group}{target.subgroupLabel && source ? ` \u00b7 ${sourceText(source,target.subgroupLabel,$locale)}` : ""}</strong><span class="hint">{target.notebookTitle ?? target.root.split(/[\\/]/).pop()}</span></div><button disabled={busy} onclick={()=>void run(()=>handoffForget(addonId,group))}>{$t("handoff.remove")}</button></div>
  {/each}
  {#if problem}<p class="problem" role="status">{renderMessage(problem,$t)}</p>{/if}
</section>
<style>
  section {display:flex;flex-direction:column;gap:12px;padding:18px 0;border-top:1px solid var(--edge-soft);font-size:var(--text-md);overflow-wrap:anywhere;}
  .row {display:flex;align-items:center;justify-content:space-between;gap:12px;}
  .copy {display:flex;flex-direction:column;gap:4px;min-width:0;}
  h3,p {margin:0;} h3 {font-size:var(--text-md);font-weight:600;}
  .hint {color:var(--muted);font-size:var(--text-sm);line-height:1.5;}
  .problem {color:var(--oxide-text);font-size:var(--text-sm);}
  button {min-height:var(--control);padding:0 12px;background:var(--wash);color:var(--text);border:0;border-radius:var(--radius);font:inherit;cursor:pointer;}
  button:hover:enabled {background:var(--wash-strong);}button:disabled {opacity:var(--disabled);cursor:default;}
  button:focus-visible {outline:2px solid var(--blueprint-light);outline-offset:2px;}
</style>
