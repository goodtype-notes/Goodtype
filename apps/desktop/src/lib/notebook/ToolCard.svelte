<script lang="ts">
  import type { Snippet } from "svelte";
  import { patternLabel } from "../i18n/labels";
  import { MIN_PATTERN_SPACING, MAX_PATTERN_SPACING } from "../ink/pattern";
  import { t, formatNumber, displayLocale } from "../i18n";
  import { centredDash } from "./dash";
  import { placePalettePopup } from "./palettePopup";
  import type { PaletteDock } from "./palette";
  import type { ShapeStyle, StrokePattern } from "../model";
  import { patternDashArray } from "../shape/geometry";
  import { NIB_PATHS } from "./instruments";
  import StepSlider from "./StepSlider.svelte";
  import {
    MM_PER_PT,
    penTypes,
    penType,
    type PenPreset,
    type PenTypeId,
  } from "../settings";

  // Tool behaviour lives here; width, pattern and colour are edited at their rail controls.
  let {
    dock,
    tool,
    label,
    preset,
    smoothing = 0,
    addonStyle,
    anchor,
    children,
    onPatternChange,
    onSpacingChange,
    opacity = 1,
    straighten = false,
    behindInk = true,
    taperEnds = false,
    onChange,
    onSmoothingChange,
    onOpacityChange,
    onStraightenChange,
    onBehindInkChange,
    onTaperEndsChange,
    onClose,
  }: {
    /** Which edge the rail is on, so the pointer faces back toward the tile that opened this. */
    dock: PaletteDock;
    tool: "pen" | "highlighter" | "addon";
    label: string;
    preset?: PenPreset;
    smoothing?: number;
    addonStyle?: ShapeStyle;
    anchor?: HTMLElement;
    children?: Snippet;
    onPatternChange?: (pattern: StrokePattern) => void;
    onSpacingChange?: (spacing: number) => void;
    opacity?: number;
    straighten?: boolean;
    behindInk?: boolean;
    taperEnds?: boolean;
    onChange?: (preset: PenPreset) => void;
    onSmoothingChange?: (smoothing: number) => void;
    onOpacityChange?: (opacity: number) => void;
    onStraightenChange?: (straighten: boolean) => void;
    onBehindInkChange?: (behindInk: boolean) => void;
    onTaperEndsChange?: (taperEnds: boolean) => void;
    onClose: () => void;
  } = $props();

  const SMOOTHING_STEPS = $derived([
    { label: $t("library.none"), value: 0 },
    { label: $t("workspace.low"), value: 0.15 },
    { label: $t("workspace.med"), value: 0.35 },
    { label: $t("workspace.high"), value: 0.6 },
  ]);

  const mm = (pt: number) => $t("workspace.mm2", { "value1": formatNumber(pt * MM_PER_PT, { minimumFractionDigits: 2, maximumFractionDigits: 2 }, $displayLocale) });
  const nearestSmoothing = $derived(
    SMOOTHING_STEPS.reduce((best, step) =>
      Math.abs(step.value - smoothing) < Math.abs(best.value - smoothing) ? step : best,
    ),
  );

  /// Switching nib adopts that nib's character; the colour is the writer's and is kept.
  function chooseNib(id: PenTypeId) {
    const type = penType(id);
    if (!preset) return;
    onChange?.({ ...preset, type: id, pressure: type.pressure, widthPt: type.widthPt });
    onSmoothingChange?.(type.smoothing);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    onClose();
  }
</script>

{#snippet sectionLabel(title: string, value?: string, hint?: string)}
  <div class="section-label">
    <span class="eyebrow">
      {title}{#if hint}<span class="hint"> · {hint}</span>{/if}
    </span>
    {#if value}<span class="value">{value}</span>{/if}
  </div>
{/snippet}

{#snippet toggleRow(name: string, checked: boolean, onToggle: () => void, note?: string)}
  <div class="row">
    <span class="row-name">
      {name}
      {#if note}<span class="row-note">{note}</span>{/if}
    </span>
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={name}
      class:on={checked}
      class="toggle"
      onclick={onToggle}
    ><span></span></button>
  </div>
{/snippet}

{#snippet choiceRow(name: string, options: { label: string; value: number }[], current: number, onPick: (value: number) => void)}
  <div class="row" class:stacked={tool === "addon"}>
    <span class="row-name">{name}</span>
    <div class="segmented" role="group" aria-label={name}>
      {#each options as option (option.label)}
        <button
          type="button"
          class:current={option.value === current}
          aria-pressed={option.value === current}
          aria-label={option.label}
          title={option.label}
          onclick={() => onPick(option.value)}
        >{option.label}</button>
      {/each}
    </div>
  </div>
{/snippet}

<div
  class="tool-card"
 
  class:anchored={!!anchor}
  use:placePalettePopup={anchor ? { anchor, dock, onDismiss: onClose } : undefined}
  class:point-down={dock === "bottom"}
  class:point-up={dock === "top"}
  class:point-left={dock === "left"}
  class:point-right={dock === "right"}
  role="dialog"
  tabindex="-1"
  aria-label={$t("workspace.settings", { "label": label })}
  onkeydown={keydown}
>
  <span class="arrow" aria-hidden="true"></span>
  <header>
    <span class="name">{label}</span>
    {#if preset || addonStyle}<span class="meta">{mm(addonStyle?.strokeWidthPt ?? preset!.widthPt)}</span>{/if}
    <button type="button" class="chrome" aria-label={$t("workspace.closeSettings")} onclick={onClose}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
    </button>
  </header>

    <div class="body">
      {#if tool === "addon"}
        {@render children?.()}
        {#if addonStyle}
          {@const current = addonStyle.pattern ?? "solid"}
          <section class="rows">
            {@render choiceRow($t("workspace.linePattern"),
              (["solid", "dashed", "dotted"] as const).map((pattern, value) => ({ value, label: patternLabel(pattern, $t) })),
              ["solid", "dashed", "dotted"].indexOf(current),
              (index) => onPatternChange?.((["solid", "dashed", "dotted"] as const)[index]))}
            {#if current !== "solid"}
              <StepSlider name={$t("workspace.patternSpacing")} value={addonStyle.patternSpacing ?? 1}
                min={MIN_PATTERN_SPACING} max={MAX_PATTERN_SPACING} step={0.05}
                valueText={formatNumber(addonStyle.patternSpacing ?? 1, { maximumFractionDigits: 2 }, $displayLocale)}
                onInput={(value) => onSpacingChange?.(value)} />
            {/if}
            <StepSlider name={$t("workspace.strokeOpacity")} value={addonStyle.opacity}
              min={0.05} max={1} step={0.05}
              valueText={formatNumber(addonStyle.opacity, { style: "percent" }, $displayLocale)}
              onInput={(value) => onOpacityChange?.(value)} />
          </section>
        {/if}
      {:else if preset}
      <!-- The choice made visible rather than numeric: the same stroke the pen will lay down. -->
      <div class="preview">
        <svg viewBox="0 0 250 42" aria-hidden="true">
          <path
            d="M12 28 C 62 -4, 92 40, 132 22 S 208 4, 240 18"
            fill="none"
            stroke={preset.color}
            stroke-width={preset.widthPt * (tool === "highlighter" ? 3 : 1.6)}
            stroke-linecap="round"
            use:centredDash={tool === "pen"
              ? patternDashArray(preset.pattern, preset.widthPt * 1.6)
              : null}
            opacity={tool === "highlighter" ? opacity : 1}
          />
        </svg>
      </div>

      {#if tool === "pen"}
        <section>
          {@render sectionLabel($t("workspace.nib"))}
          <div class="nibs" role="group" aria-label={$t("workspace.penNib")}>
            {#each penTypes($t) as type (type.id)}
              <button
                type="button"
                class="nib"
                class:current={preset.type === type.id}
                aria-pressed={preset.type === type.id}
                aria-label={type.label}
                title={`${type.label} — ${type.description}`}
                onclick={() => chooseNib(type.id)}
              >
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d={NIB_PATHS[type.id]} transform="rotate(45 12 12)" /></svg>
                <span>{type.label}</span>
              </button>
            {/each}
          </div>
        </section>
      {/if}

      <div class="divider"></div>

      <!-- One line per setting. New switches land here; see AGENT_DOC §3.9. -->
      <section class="rows">
        {#if tool === "pen"}
          {@render toggleRow($t("workspace.pressure"), preset.pressure, () => onChange?.({ ...preset, pressure: !preset.pressure }), $t("workspace.stylusForceVariesTheWidth"))}
          {#if penType(preset.type).taper > 0}
            <StepSlider name={$t("workspace.maximumTaper")} value={preset.taperLengthWidths ?? 3} min={0} max={6} step={0.25}
              valueText={$t("workspace.lineWidth", { "value1": preset.taperLengthWidths ?? 3 })} label={$t("workspace.maximumTaperLength")}
              spokenValue={$t("workspace.timesLineWidth", { "value1": preset.taperLengthWidths ?? 3 })}
              onInput={(taperLengthWidths) => onChange?.({ ...preset, taperLengthWidths })} />
          {/if}
        {:else}
          <StepSlider name={$t("workspace.strokeOpacity")} value={opacity} min={0.1} max={1} step={0.05}
            valueText={`${Math.round(opacity * 100)}%`} onInput={(next) => onOpacityChange?.(next)} />
          {@render toggleRow($t("workspace.straightenToLines"), straighten, () => onStraightenChange?.(!straighten))}
          {@render toggleRow($t("workspace.drawBehindInk"), behindInk, () => onBehindInkChange?.(!behindInk))}
          {@render toggleRow($t("workspace.taperedEnds"), taperEnds, () => onTaperEndsChange?.(!taperEnds), $t("workspace.offKeepsTheFullWidthToBoth"))}
        {/if}
        {@render choiceRow($t("workspace.stabiliser"), SMOOTHING_STEPS, nearestSmoothing.value, (next) => onSmoothingChange?.(next))}
      </section>
      {/if}
    </div>
</div>

<style>
  /* Fixed width in every state. New settings extend the body, which scrolls, so the card can
     never push itself off the canvas the way a growing palette column did. */
  .tool-card {
    position: relative;
    display: flex;
    width: 296px;
    /* Sized against the canvas it hangs over, not the window: the workspace loses the command
       strip, the status strip and the chrome's own padding before the card gets any room. */
    max-height: min(520px, calc(100vh - 200px));
    flex-direction: column;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    box-shadow: var(--shadow-panel);
    color: var(--text);
  }

  .tool-card.anchored { position: fixed; z-index: 60; }

  /* A rotated square with two of its borders kept, so the pointer reads as a corner of the card
     rather than a separate shape sitting next to it. */
  .arrow {
    position: absolute;
    width: 10px;
    height: 10px;
    background: var(--panel);
    transform: rotate(45deg);
  }

  .point-down .arrow {
    bottom: -6px;
    left: clamp(12px, calc(var(--arrow, 148px) - 5px), 274px);
    border-right: 1px solid var(--edge);
    border-bottom: 1px solid var(--edge);
  }

  .point-up .arrow {
    top: -6px;
    left: clamp(12px, calc(var(--arrow, 148px) - 5px), 274px);
    border-top: 1px solid var(--edge);
    border-left: 1px solid var(--edge);
  }

  .point-left .arrow {
    top: clamp(12px, calc(var(--arrow, 150px) - 5px), calc(100% - 22px));
    left: -6px;
    border-bottom: 1px solid var(--edge);
    border-left: 1px solid var(--edge);
  }

  .point-right .arrow {
    top: clamp(12px, calc(var(--arrow, 150px) - 5px), calc(100% - 22px));
    right: -6px;
    border-top: 1px solid var(--edge);
    border-right: 1px solid var(--edge);
  }

  header {
    position: relative;
    display: flex;
    height: var(--control);
    flex: none;
    align-items: center;
    padding: 0 6px 0 12px;
    border-bottom: 1px solid var(--edge-soft);
    gap: 8px;
    margin-top: 4px;
  }

  .name {
    overflow: hidden;
    flex: 1;
    font-size: var(--text-lg);
    font-weight: 600;
    line-height: 1.25;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    flex: none;
    color: var(--quiet);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }

  .chrome {
    display: grid;
    width: var(--control-dense);
    height: var(--control-dense);
    flex: none;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    place-items: center;
  }

  .chrome:hover { background: var(--wash); color: var(--text); }
  .chrome:active { background: var(--wash-strong); }
  .chrome svg {
    width: var(--icon-dense);
    height: var(--icon-dense);
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: var(--stroke-dense);
  }

  .body {
    display: flex;
    min-height: 0;
    flex-direction: column;
    padding: 12px;
    gap: 12px;
    overflow-y: auto;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .section-label {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }

  /* Field label: sentence case, 12px/600 muted. */
  .eyebrow {
    color: var(--muted);
    font-size: var(--text-sm);
    font-weight: 600;
  }

  .eyebrow .hint { color: var(--quiet); font-weight: 400; }

  .section-label .value {
    color: var(--muted);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }

  .preview {
    display: grid;
    height: 56px;
    flex: none;
    border-radius: var(--radius);
    background: var(--paper);
    place-items: center;
    overflow: hidden;
  }

  .preview svg { width: 100%; height: 42px; }

  .nibs { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }

  .nib {
    display: flex;
    min-height: 64px;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 8px 4px;
    gap: 4px;
    border: 1px solid var(--edge);
    transition: background var(--fast) ease, border-color var(--fast) ease;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
    place-items: center;
  }

  .nib svg {
    width: var(--icon);
    height: var(--icon);
    fill: none;
    stroke: currentColor;
    stroke-linejoin: round;
    stroke-width: var(--stroke);
  }

  .nib:hover { background: var(--wash); border-color: var(--edge-strong); }
  .nib:active { background: var(--wash-strong); }
  .nib.current { border-color: var(--accent-edge); background: var(--accent-fill); color: var(--text); font-weight: 600; }

  .divider { height: 1px; flex: none; background: var(--edge-soft); }

  /* One setting per band, divided the same way in the pen and highlighter cards. */
  .rows { gap: 12px; }
  /* Global so a StepSlider, whose root is styled in its own component, is divided too. */
  .rows > :global(:not(:first-child)) { padding-top: 12px; border-top: 1px solid var(--edge-soft); }

  .row {
    display: flex;
    min-height: var(--control-dense);
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .row.stacked { display: grid; gap: 5px; }
  .stacked .row-name { color: var(--text); }
  .stacked .segmented button { flex: 1; min-height: var(--control-dense); }

  .row-name {
    display: flex;
    min-width: 0;
    flex-direction: column;
    font-size: var(--text-md);
    gap: 2px;
  }

  .row-note { color: var(--quiet); font-size: var(--text-sm); }

  .toggle {
    position: relative;
    width: 34px;
    height: 20px;
    flex: none;
    padding: 0;
    border: 0;
    border-radius: var(--radius-pill);
    background: var(--track);
    cursor: pointer;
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
  .toggle:hover:not(.on) { background: var(--edge-strong); }

  .segmented {
    display: flex;
    flex: none;
    padding: 3px;
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    background: var(--inset);
    gap: 2px;
  }

  .segmented button {
    min-height: 26px;
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
    transition: background var(--fast) ease, color var(--fast) ease;
  }

  .segmented button:hover:not(.current) { background: var(--wash); color: var(--text); }

  .segmented button.current { background: var(--accent-fill); box-shadow: inset 0 0 0 1px var(--accent-edge); color: var(--text); font-weight: 600; }


  .nib:focus-visible,
  .toggle:focus-visible,
  .chrome:focus-visible,
  .segmented button:focus-visible {
    outline: 2px solid var(--blueprint-light);
    outline-offset: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    .toggle span,
    .nib,
    .segmented button { transition: none; }
  }
</style>
