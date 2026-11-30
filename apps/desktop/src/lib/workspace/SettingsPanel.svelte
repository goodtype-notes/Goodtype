<script lang="ts">
  import { opalRegistrationStatus, opalPickFolder, opalForget } from "../ipc/opal";
  import AppUpdates from "./AppUpdates.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import AddonSettings from "./addons/AddonSettings.svelte";
  import { matchesField } from "./addons/formModel";
  import { locale as addonLocale } from "../i18n";
  import { addonContributions, type AddonContribution, listAddons, resetAddonPolicy, setAddonAutoCheck, setAddonDirectApply, type AddonManager } from "../ipc/addons";
  import CodexSettings from "../helper/CodexSettings.svelte";
  import HelperSetup from "../helper/HelperSetup.svelte";
  import { onMount, tick, untrack } from "svelte";
  import { typstFontFamilies } from "../ipc/typst";
  import { t, notice, renderMessage, type UiText } from "../i18n";
  import type { AppSettings } from "../settings";
  import {
    settingGroups,
    searchSettings,
    type SettingActions,
    type SettingGroup,
    type SettingItem,
  } from "./settingsSchema";

  /**
   * App-level preferences: a list of categories and the settings inside the one you picked.
   *
   * It used to be a single scrolling column of hand-written sections, which worked at five and
   * would not have worked at fifteen — the column simply got longer, with no way to reach a
   * setting except to scroll past every setting before it. Now the categories are a list, and
   * a search field reaches anything by name.
   *
   * What is in here is what belongs to no single tool. Nib, width and colour are on the palette,
   * one tap from the page; putting them behind a window would be a step backwards from that.
   *
   * The settings themselves are described in `settingsSchema.ts`. This file knows how to draw a
   * toggle, a choice and a slider, and nothing about what any particular preference means.
   */
  let {
    settings,
    actions,
    onChange,
    onClose,
    selectedBlockFont = null,
    onFontChange,
    initialGroup = "appearance",
    themes = [],
  }: {
    settings: AppSettings;
    /** What the entries that *do* something rather than store something should call. */
    actions: SettingActions;
    onChange: (settings: AppSettings) => void;
    onClose: () => void;
    selectedBlockFont?: string | null;
    onFontChange?: (font: string) => void;
    initialGroup?: string;
    themes?: { value: string; label: string }[];
  } = $props();

  let fonts = $state<string[]>(["DejaVu Sans Mono", "Libertinus Serif", "New Computer Modern"]);
  let fontLoadFailed = $state(false);
  let opalRegistration = $state<UiText>();
  $effect(() => {
    settings.opalEnabled;
    if (!("__TAURI_INTERNALS__" in window)) return;
    const timer = setTimeout(() => {
      void opalRegistrationStatus().then(error => {
        opalRegistration = error ? notice(error === "opal.foreign" ? "opal.foreign" : "opal.error", {error}) : undefined;
      }).catch(error => { opalRegistration = notice("opal.error", {error:String(error)}); });
    }, 800);
    return () => clearTimeout(timer);
  });
  onMount(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    void typstFontFamilies().then(value => { fonts = value; }).catch(() => { fontLoadFailed = true; });
  });
  let contributions = $state.raw<AddonContribution[]>([]);
  let addonManager = $state.raw<AddonManager>();
  const groups = $derived(settingGroups($t, [...new Set([...fonts, settings.inlineTextFont, selectedBlockFont].filter((font): font is string => Boolean(font)))], settings.aiHelper.enabled, themes, contributions, $addonLocale));
  let addonError = $state<"loadFailed" | "policyFailed" | null>(null);
  let confirmReset = $state(false);
  let policyPending = $state(false);

  let addonRequest = 0;
  async function refreshAddons() {
    const request = ++addonRequest;
    void addonContributions().then(found => { if (request === addonRequest) contributions = found; }).catch(() => {});
    try {
      const next = await listAddons();
      if (request !== addonRequest) return;
      addonManager = next;
      if (addonError === "loadFailed") addonError = null;
    } catch {
      if (request === addonRequest) addonError = "loadFailed";
    }
  }

  async function resetPolicy() {
    confirmReset = false;
    policyPending = true;
    addonError = null;
    try {
      await resetAddonPolicy();
      await refreshAddons();
    } catch {
      addonError = "policyFailed";
    } finally {
      policyPending = false;
    }
  }

  $effect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    void refreshAddons();
  });

  async function toggleAddonPolicy(preference: "autoCheck" | "allowDirectApply") {
    if (!addonManager || policyPending) return;
    policyPending = true;
    addonError = null;
    try {
      if (preference === "autoCheck") await setAddonAutoCheck(!addonManager.autoCheck);
      else await setAddonDirectApply(null, !addonManager.allowDirectApply);
      await refreshAddons();
    } catch {
      addonError = "policyFailed";
    } finally {
      policyPending = false;
    }
  }

  let groupId = $state(untrack(() => initialGroup));
  $effect(() => { if (!groups.some(group => group.id === groupId)) groupId = "appearance"; });
  let query = $state("");
  let panel = $state<HTMLElement>();
  let field = $state<HTMLInputElement>();

  const group = $derived<SettingGroup>(
    groups.find((entry) => entry.id === groupId) ?? groups[0],
  );
  const hits = $derived(searchSettings(query, groups));
  const addonHits = $derived(contributions.filter(addon => addon.settings.some(field => matchesField(addon, field, query, $addonLocale))));
  const addonHitCount = $derived(addonHits.reduce((count, addon) => count +
    addon.settings.filter(field => matchesField(addon, field, query, $addonLocale)).length, 0));
  const searching = $derived(query.trim().length > 0);

  function apply(item: SettingItem, value: boolean | string | number) {
    if (item.id === "inlineTextFont" && onFontChange) { onFontChange(value as string); return; }
    const control = item.control;
    if (control.kind === "toggle") onChange(control.write(settings, value as boolean));
    else if (control.kind === "choice" || control.kind === "select") onChange(control.write(settings, value as string));
    else if (control.kind === "slider" || control.kind === "number") onChange(control.write(settings, value as number));
  }

  /// Arrow keys walk the category list, the way they walk every other group in this app.
  function moveWithin(event: KeyboardEvent) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const list = (event.currentTarget as HTMLElement).closest<HTMLElement>("[role='tablist']");
    const items = list ? [...list.querySelectorAll<HTMLButtonElement>("button")] : [];
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    if (current < 0) return;
    event.preventDefault();
    const next = items[(current + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length];
    next?.focus();
    next?.click();
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      // Escape clears a search before it closes the window: the first press should undo the
      // thing that changed the view, not the thing that opened it.
      if (searching) {
        query = "";
        void tick().then(() => field?.focus());
      } else onClose();
      return;
    }
    if (event.key !== "Tab" || !panel) return;
    const stops = [...panel.querySelectorAll<HTMLElement>("button, input, select, summary")].filter(
      (stop) => !(stop as HTMLButtonElement).disabled && stop.tabIndex >= 0 && stop.getClientRects().length > 0,
    );
    if (stops.length < 2) return;
    const first = stops[0];
    const last = stops[stops.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  /// Opens on the search field: with enough preferences, naming one is faster than finding it.
  $effect(() => {
    field?.focus();
  });
</script>

{#snippet control(item: SettingItem)}
  {#if item.control.kind === "toggle"}
    {@const on = item.control.read(settings)}
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={item.label}
      class:on
      class="toggle"
      disabled={item.control.locked?.(settings) ?? false}
      onclick={() => apply(item, !on)}
    ><span></span></button>
  {:else if item.control.kind === "addonPolicy"}
    {@const preference = item.control.preference}
    {@const enabled = addonManager?.[preference] ?? (preference === "autoCheck")}
    <button type="button" role="switch" aria-checked={enabled}
      aria-label={item.label} aria-describedby={item.hint ? item.id + "-hint" : undefined}
      class="toggle" class:on={enabled}
      disabled={!addonManager || addonManager.recovery || policyPending} onclick={() => void toggleAddonPolicy(preference)}><span></span></button>
    {#if addonManager?.recovery && preference === "allowDirectApply"}
      <p role="alert" class="hint">{$t("addons.manager.recovery")}</p>
      <button type="button" class="run" disabled={policyPending} onclick={() => confirmReset = true}>
        {$t("addons.manager.resetPolicy")}
      </button>
    {/if}
    {#if addonError}<p role="alert" class="hint">{$t(`addons.manager.${addonError}`)}</p>{/if}
  {:else if item.control.kind === "action"}
    {@const control = item.control}
    <button type="button" class="run" onclick={() => control.run(actions)}>{control.buttonLabel}</button>
  {:else if item.control.kind === "choice"}
    {@const current = item.control.read(settings)}
    <div class="choices" role="radiogroup" aria-label={item.label}>
      {#each item.control.options as option (option.value)}
        <button
          type="button"
          role="radio"
          class="choice"
          class:on={option.value === current}
          aria-checked={option.value === current}
          title={option.hint}
          onclick={() => apply(item, option.value)}
        >{option.label}</button>
      {/each}
    </div>
  {:else if item.control.kind === "select"}
    <span class="select-shell">
    <select class="setting-select" aria-label={item.label} value={item.id === "inlineTextFont" ? selectedBlockFont ?? settings.inlineTextFont : item.control.read(settings)}
      onchange={event => apply(item, event.currentTarget.value)}>
      {#each item.control.options as option (option.value)}<option value={option.value}>{option.label}</option>{/each}
    </select>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m7 10 5 5 5-5" /></svg>
    </span>
    {#if item.id === "inlineTextFont" && fontLoadFailed}<span class="hint" role="status">{$t("settings.fontListUnavailable")}</span>{/if}
  {:else if item.control.kind === "slider"}
    {@const value = item.control.read(settings)}
    <div class="slider">
      <input
        type="range"
        min={item.control.min}
        max={item.control.max}
        step={item.control.step}
        {value}
        aria-label={item.label}
        oninput={(event) => apply(item, Number(event.currentTarget.value))}
      />
      <output>{item.control.format(value)}</output>
    </div>
  {:else if item.control.kind === "number"}
    {@const control = item.control}
    <!-- Applied on change (blur or Enter), so typing "25" never saves a 2 on the way. -->
    <input
      class="number"
      type="number"
      inputmode="numeric"
      min={control.min}
      max={control.max}
      step="1"
      value={control.read(settings)}
      aria-label={item.label}
      onchange={(event) => {
        const input = event.currentTarget;
        const value = input.valueAsNumber;
        if (Number.isFinite(value)) apply(item, value);
        input.value = String(control.read(settings));
      }}
    />
  {/if}
{/snippet}

{#snippet setting(item: SettingItem, where?: string)}
  <div class="setting" class:stacked={item.control.kind !== "toggle" && item.control.kind !== "addonPolicy"}>
    <div class="words">
      <span class="name">{item.label}</span>
      {#if where}<span class="where">{where}</span>{/if}
      {#if item.hint}<span class="hint" id={item.id + "-hint"}>{item.hint}</span>{/if}
    </div>
    {@render control(item)}
  </div>
{/snippet}

<div class="panel-scrim" role="presentation" data-preserve-selection>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    bind:this={panel}
    class="panel"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label={$t("library.settings")}
    onkeydown={keydown}
  >
    <header>
      <div class="subject">
        <span class="eyebrow">{$t("workspace.localPreferences")}</span>
        <strong>{$t("library.settings")}</strong>
      </div>

      <label class="search">
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.6-3.6" /></svg>
        <input
          bind:this={field}
          bind:value={query}
          type="search"
          placeholder={$t("workspace.searchSettings")}
          aria-label={$t("workspace.searchSettings")}
          spellcheck="false"
        />
      </label>

      <button type="button" class="close" aria-label={$t("workspace.closeSettings")} onclick={onClose}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
      </button>
    </header>

    <div class="body">
      <!-- Categories rather than a longer column: reaching a preference should not mean
           scrolling past every preference that was added before it. -->
      <div class="nav" role="tablist" aria-label={$t("workspace.settingCategories")} aria-orientation="vertical">
        {#each groups as entry (entry.id)}
          <button
            type="button"
            role="tab"
            class:on={!searching && entry.id === groupId}
            aria-selected={!searching && entry.id === groupId}
            tabindex={entry.id === groupId ? 0 : -1}
            onkeydown={moveWithin}
            onclick={() => {
              query = "";
              groupId = entry.id;
            }}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d={entry.icon} /></svg>
            {entry.title}
          </button>
        {/each}
      </div>

      <div class="pane">
        {#if searching}
          <div class="pane-head">
            <h2>{$t("counts.results", { count: hits.length + addonHitCount })}</h2>
          </div>
          {#if hits.length || addonHitCount}
            <div class="settings">
              {#each hits as hit (hit.item.id)}
                {@render setting(hit.item, hit.group.title)}
              {/each}
              {#each addonHits as addon (addon.addonId)}
                <AddonSettings {addon} {query} disabled={addonManager?.recovery} />
              {/each}
            </div>
          {:else}
            <p class="empty">
              {$t("workspace.nothingMatchesNibWidthAndColourAre", { "query": query })}
            </p>
          {/if}
        {:else}
          <div class="pane-head">
            <h2>{group.title}</h2>
            {#if group.blurb}<p class="blurb">{group.blurb}</p>{/if}
          </div>
          <div class="settings">
            {#each group.items as item, index (item.id)}
              {#if item.section && item.section !== group.items[index - 1]?.section}
                <h3 class="setting-section">{item.section}</h3>
              {/if}
              {@render setting(item)}
            {/each}
            {#if group.id === "opal"}
              {#if opalRegistration}<p role="status">{renderMessage(opalRegistration,$t)}</p>{/if}
              <p>{settings.opalFolder ?? $t("opal.folder")}</p>
              <button type="button" onclick={async () => { const folder = await opalPickFolder(settings.uiLanguage); if (folder) onChange({...settings,opalFolder:folder}); }}>{$t("opal.pickFolder")}</button>
              <h3>{$t("opal.courses")}</h3>
              {#each Object.entries(settings.opalCourses) as [course, link]}
                <p>{link.courseTitle || course}: {link.root.split(/[\\/]/).pop()} <button type="button" onclick={async () => { await opalForget(course); const courses = {...settings.opalCourses}; delete courses[course]; onChange({...settings,opalCourses:courses}); }}>{$t("opal.remove")}</button></p>
              {/each}
            {/if}
            {#if group.id === "updates"}{#key settings.includeBetaReleases}<AppUpdates autoCheck={initialGroup === "updates"} restart={actions.restartForUpdate} beta={settings.includeBetaReleases} />{/key}{/if}
            {#if group.id === "aiHelper" && settings.aiHelper.enabled}<CodexSettings {settings} {onChange} /><HelperSetup />{/if}
          </div>
        {/if}
      </div>
    </div>
  </div>
</div>

{#if confirmReset}
  <ConfirmDialog title={$t("addons.manager.resetTitle")} detail={$t("addons.manager.resetDetail")}
    confirmLabel={$t("addons.manager.resetPolicy")} onCancel={() => confirmReset = false}
    onConfirm={() => void resetPolicy()} />
{/if}

<style>
  .select-shell { position: relative; display: inline-flex; width: min(360px, 100%); }
  .setting-select { box-sizing: border-box; width: 100%; height: var(--control); padding: 0 32px 0 12px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--inset); color: var(--text); color-scheme: dark; font: inherit; font-size: var(--text-md); appearance: none; transition: border-color var(--fast) ease; }
  .setting-select:hover { border-color: var(--edge-strong); }
  .select-shell svg { position: absolute; top: 50%; right: 10px; width: var(--icon-dense); height: var(--icon-dense); transform: translateY(-50%); fill: none; stroke: var(--muted); stroke-width: var(--stroke-dense); stroke-linecap: round; stroke-linejoin: round; pointer-events: none; }
  .panel-scrim {
    position: fixed;
    z-index: 80;
    inset: 0;
    display: grid;
    background: rgb(8 10 12 / 60%);
    place-items: center;
    animation: scrim-in var(--enter) ease-out;
  }

  @keyframes scrim-in {
    from { opacity: 0; }
  }

  .panel {
    display: flex;
    width: min(760px, calc(100vw - 32px));
    height: min(560px, calc(100vh - 80px));
    flex-direction: column;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    box-shadow: var(--shadow-modal);
    color: var(--text);
    font: var(--text-md) var(--font-ui);
    overflow: hidden;
    animation: panel-in var(--enter) ease-out;
  }

  .panel:focus { outline: none; }

  @keyframes panel-in {
    from { opacity: 0; transform: translateY(4px); }
  }

  header {
    display: flex;
    flex: none;
    align-items: center;
    padding: 16px 16px 16px 24px;
    border-bottom: 1px solid var(--edge-soft);
    gap: 16px;
  }

  .subject { display: flex; min-width: 0; flex-direction: column; gap: 2px; }
  .subject strong { font-family: var(--font-display); font-size: var(--text-xl); font-weight: 600; line-height: 1.25; }

  /* "Local preferences" qualifies the title, so it reads after it as a lead line. */
  .eyebrow {
    order: 1;
    color: var(--muted);
    font-size: var(--text-sm);
  }

  .search {
    display: flex;
    height: var(--control);
    flex: 1;
    align-items: center;
    max-width: 300px;
    margin-left: auto;
    padding: 0 12px;
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    background: var(--inset);
    color: var(--muted);
    gap: 8px;
    transition: border-color var(--fast) ease;
  }

  .search:hover { border-color: var(--edge-strong); }
  .search:focus-within { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }

  .search svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-width: var(--stroke-dense);
  }

  .search input {
    width: 100%;
    border: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: var(--text-md);
    outline: none;
  }

  .search input::placeholder { color: var(--quiet); }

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
  .close:active { background: var(--wash-strong); }

  .close svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-width: var(--stroke-dense);
  }

  .body { display: flex; min-height: 0; flex: 1; }

  .nav {
    display: flex;
    width: 200px;
    flex: none;
    flex-direction: column;
    padding: 12px;
    border-right: 1px solid var(--edge-soft);
    gap: 4px;
    overflow-y: auto;
  }

  .nav button {
    display: flex;
    height: var(--control);
    flex: none;
    align-items: center;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: var(--text-md);
    text-align: left;
    cursor: pointer;
    gap: 12px;
    transition: background var(--fast) ease, color var(--fast) ease;
  }

  .nav button:hover { background: var(--wash); color: var(--text); }
  .nav button:active { background: var(--wash-strong); }
  .nav button.on { background: var(--accent-fill); color: var(--text); font-weight: 600; }

  .nav svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: var(--stroke-dense);
  }

  .pane {
    min-width: 0;
    flex: 1;
    padding: 24px;
    overflow-y: auto;
  }

  .pane-head { margin-bottom: 12px; }
  .pane-head h2 { margin: 0; font-size: var(--text-lg); font-weight: 600; line-height: 1.25; }

  .blurb {
    max-width: 52ch;
    margin: 4px 0 0;
    color: var(--muted);
    font-size: var(--text-sm);
    line-height: 1.4;
  }

  .setting-section { margin: 24px 0 12px; color: var(--text); font-size: var(--text-md); font-weight: 600; }

  .settings { display: flex; flex-direction: column; }

  .setting {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    padding: 12px 0;
    border-top: 1px solid var(--edge-soft);
    gap: 24px;
  }

  .setting:first-child { border-top: 0; padding-top: 4px; }

  /* A slider or a set of choices needs the width, so it drops under its own label rather than
     fighting the description for the same line. */
  .setting.stacked { flex-direction: column; gap: 12px; }

  .words { display: flex; min-width: 0; flex-direction: column; gap: 4px; }
  .name { font-size: var(--text-md); line-height: 1.4; }

  .where {
    color: var(--quiet);
    font-size: var(--text-sm);
    order: -1;
  }

  .hint {
    max-width: 52ch;
    color: var(--muted);
    font-size: var(--text-sm);
    line-height: 1.4;
  }

  .toggle {
    position: relative;
    width: 34px;
    height: 20px;
    flex: none;
    margin-top: 2px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-pill);
    background: var(--track);
    cursor: pointer;
    transition: background var(--fast) ease;
  }

  .toggle span {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--muted);
    transition: transform var(--fast) ease, background var(--fast) ease;
  }

  .toggle.on { background: var(--blueprint); }
  .toggle.on span { background: var(--text); transform: translateX(14px); }
  .toggle:disabled { opacity: var(--disabled); cursor: default; }

  /* An action is not a preference, so it is a button rather than a control with a state. */
  .settings :global(.run) {
    height: var(--control);
    flex: none;
    padding: 0 16px;
    border: 0;
    border-radius: var(--radius);
    background: var(--wash);
    color: var(--text);
    font: inherit;
    font-size: var(--text-md);
    cursor: pointer;
    transition: background var(--fast) ease;
  }

  .settings :global(.run:hover:not(:disabled)) { background: var(--wash-strong); }
  .settings :global(.run:disabled) { opacity: var(--disabled); cursor: default; }

  .choices {
    display: flex;
    align-self: stretch;
    padding: 3px;
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    background: var(--inset);
    gap: 3px;
  }

  .choice {
    height: calc(var(--control) - 8px);
    flex: 1;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: var(--text-md);
    cursor: pointer;
    transition: background var(--fast) ease, color var(--fast) ease;
  }

  .choice:hover { background: var(--wash); color: var(--text); }

  .choice.on {
    background: var(--accent-fill);
    box-shadow: inset 0 0 0 1px var(--accent-edge);
    color: var(--text);
  }

  .slider {
    display: flex;
    align-self: stretch;
    align-items: center;
    gap: 12px;
  }

  .slider input { flex: 1; accent-color: var(--blueprint); }

  .number { box-sizing: border-box; width: 96px; height: var(--control); padding: 0 8px 0 12px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--inset); color: var(--text); color-scheme: dark; font: inherit; font-size: var(--text-md); font-variant-numeric: tabular-nums; }

  .slider output {
    min-width: 48px;
    color: var(--text);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .empty {
    max-width: 52ch;
    margin: 0;
    color: var(--muted);
    font-size: var(--text-md);
    line-height: 1.4;
  }

  button:focus-visible { outline: none; }

  .nav button:focus-visible,
  .close:focus-visible,
  .toggle:focus-visible,
  .choice:focus-visible,
  .settings :global(.run:focus-visible),
  .setting-select:focus-visible,
  .slider input:focus-visible,
  .number:focus-visible {
    outline: 2px solid var(--blueprint-light);
    outline-offset: 2px;
  }

  /* Inside the clipped, scrolling nav the ring sits inside the row. */
  .nav button:focus-visible { outline-offset: -2px; }

  @media (max-width: 720px) {
    .nav { width: 64px; padding: 12px 8px; }
    .nav button { justify-content: center; padding: 0; font-size: 0; gap: 0; }
  }

  @media (pointer: coarse) {
    .nav button, .close, .run, .search, .setting-select, .number { min-height: var(--control-touch); }
    .close { min-width: var(--control-touch); }
    .choice { min-height: calc(var(--control-touch) - 8px); }
  }

  @media (prefers-reduced-motion: reduce) {
    .panel-scrim,
    .panel { animation: none; }

    .toggle,
    .toggle span,
    .nav button,
    .choice,
    .close,
    .run,
    .setting-select,
    .search { transition: none; }
  }
</style>
