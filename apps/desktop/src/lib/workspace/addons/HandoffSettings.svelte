<script lang="ts">
  import HandoffLibraryPicker from "../HandoffLibraryPicker.svelte";
  import { errorReason } from "../../ipc/errors";
  import { breadcrumb } from "../../library/library";
  import { t, locale, notice, renderMessage, type UiText } from "../../i18n";
  import { sourceText, handoffSources, type HandoffSource, type HandoffTarget, handoffState, handoffResetFolder, handoffForget, handoffChangeLink, handoffSetFollower, handoffPickFolder, handoffRegistrationStatus, type HandoffState } from "../../ipc/handoff";
  let {addonId,folder,enabled}:{addonId:string;folder:string;enabled:boolean} = $props();
  let preferences = $state<HandoffState>({folder:null,targets:{}});
  let source = $state<HandoffSource>();
  let problem = $state<UiText>();
  let busy = $state(false);
  /** The link whose folder is being changed, if any. */
  let changing = $state<string|null>(null);
  const followers = $derived(source?.declaration.followers ?? []);
  async function refresh() { source = (await handoffSources()).find(s=>s.addonId===addonId); preferences = await handoffState(addonId); const error = await handoffRegistrationStatus(); problem = error ? notice(error === "handoff.foreign" ? "handoff.foreign" : "handoff.error",{error}) : undefined; }
  async function run(action:()=>Promise<unknown>) { busy=true; try {await action();await refresh();} catch(error) {const reason=errorReason(error);problem=reason==="handoff.localFolder"?notice("handoff.localFolder"):notice("handoff.error",{error:reason});} finally {busy=false;} }
  async function pick() { await handoffPickFolder(addonId,$locale); }
  function following(subgroup:string) { return preferences.followers?.[subgroup] ?? true; }
  /** "Aerodynamik · Exercises and solutions" while a follower shares this link. */
  function name(target:HandoffTarget) {
    if (!source) return target.groupTitle || target.group || "";
    const shared = followers.find(f => f.follows === target.subgroup && following(f.subgroup));
    const label = shared ? shared.combinedLabel : target.subgroupLabel;
    return [target.groupTitle || target.group, label ? sourceText(source,label,$locale) : ""].filter(Boolean).join(" · ");
  }
  const trail = (path:string|null) => breadcrumb(path ?? "",$t("library.library")).map(c => c.name).join(" › ");
  // The store replaces its addon list every 650 ms; reload only when these values change, and
  // keep the buttons enabled while doing so.
  const inputs = $derived(`${addonId}\n${enabled}\n${folder}`);
  $effect(()=>{inputs;if("__TAURI_INTERNALS__" in window) void refresh().catch(error=>{problem=notice("handoff.error",{error:errorReason(error)});});});
</script>
<section aria-label={$t("handoff.folder")}>
  <div class="row"><div class="copy"><h3>{$t("handoff.folder")}</h3><span class="hint">{preferences.folder ?? $t("handoff.defaultFolder",{folder})}</span></div><button class="control" disabled={busy} onclick={()=>void run(pick)}>{$t("handoff.pickFolder")}</button></div>
  <div class="row"><span class="hint">{$t("handoff.defaultFolder",{folder})}</span><button class="control" disabled={busy || !preferences.folder} onclick={()=>void run(()=>handoffResetFolder(addonId))}>{$t("handoff.resetFolder")}</button></div>

  {#each followers as follower (follower.subgroup)}
    <label class="row">
      <span class="copy"><strong>{source ? sourceText(source,follower.label,$locale) : follower.label}</strong></span>
      <span class="toggle">
        <input type="checkbox" role="switch" disabled={busy} checked={following(follower.subgroup)} onchange={event => { const on = event.currentTarget.checked; void run(()=>handoffSetFollower(addonId,follower.subgroup,on)); }} />
        <span class="track"><span></span></span>
      </span>
    </label>
  {/each}

  <h3>{$t("handoff.links")}</h3>
  {#each Object.entries(preferences.targets) as [key,target] (key)}
    <div class="link">
      <div class="row">
        <div class="copy"><strong>{name(target)}</strong><span class="hint">{trail(target.folder)}</span></div>
        <div class="buttons">
          <button class="text" disabled={busy} onclick={()=>changing = changing === key ? null : key}>{$t("handoff.change")}</button>
          <button class="text" disabled={busy} onclick={()=>void run(()=>handoffForget(addonId,key))}>{$t("handoff.unlink")}</button>
        </div>
      </div>
      {#if changing === key}
        <HandoffLibraryPicker initialPath={target.folder ?? ""} disabled={busy} onCancel={()=>changing=null} onPick={path=>{changing=null;void run(()=>handoffChangeLink(addonId,key,path));}} />
      {/if}
    </div>
  {:else}
    <p class="hint">{$t("handoff.noLinks")}</p>
  {/each}
  {#if problem}<p class="problem" role="status">{renderMessage(problem,$t)}</p>{/if}
</section>
<style>
  section {display:flex;flex-direction:column;gap:12px;padding:18px 0;border-top:1px solid var(--edge-soft);font-size:var(--text-md);overflow-wrap:anywhere;}
  .row {display:flex;align-items:center;justify-content:space-between;gap:12px;}
  .copy {display:flex;flex-direction:column;gap:4px;min-width:0;}
  .link {display:grid;gap:8px;}
  .buttons {display:flex;gap:4px;flex:none;}
  h3,p {margin:0;} h3 {font-size:var(--text-md);font-weight:600;margin-top:8px;}
  strong {font-weight:600;}
  .hint {color:var(--muted);font-size:var(--text-sm);line-height:1.5;}
  .problem {color:var(--oxide-text);font-size:var(--text-sm);}
  section :global(:is(.control,.primary)) {min-height:var(--control);padding:0 12px;border:0;border-radius:var(--radius);font:inherit;cursor:pointer;flex:none;}
  section :global(.control) {background:var(--wash);color:var(--text);}
  section :global(.control:hover:enabled) {background:var(--wash-strong);}
  section :global(.primary) {background:var(--blueprint);color:var(--on-accent);font-weight:600;}
  section :global(.primary:hover:enabled) {background:var(--blueprint-hover);}
  section :global(.actions) {display:flex;justify-content:flex-end;gap:8px;}
  .text {min-height:var(--control-dense);padding:0 10px;border:0;border-radius:var(--radius);background:transparent;color:var(--blueprint-light);font:inherit;cursor:pointer;}
  .text:hover:enabled {background:var(--wash);}
  section :global(button:disabled) {opacity:var(--disabled);cursor:default;}
  section :global(button:focus-visible) {outline:2px solid var(--blueprint-light);outline-offset:2px;}
  .toggle {position:relative;display:grid;flex:none;width:34px;height:var(--control);align-items:center;}
  .toggle input {position:absolute;inset:0;width:100%;height:100%;margin:0;opacity:0;cursor:pointer;}
  .track {height:20px;border-radius:var(--radius-pill);background:var(--track);pointer-events:none;transition:background var(--fast);}
  .track > span {display:block;width:14px;height:14px;margin:3px;border-radius:50%;background:var(--muted);transition:transform var(--fast);}
  input:checked + .track {background:var(--blueprint);}
  input:checked + .track > span {background:var(--text);transform:translateX(14px);}
  input:focus-visible + .track {outline:2px solid var(--blueprint-light);outline-offset:2px;}
  @media (prefers-reduced-motion: reduce) {.track,.track > span {transition:none;}}
</style>
