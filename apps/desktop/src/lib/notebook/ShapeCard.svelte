<script lang="ts">
  import { t, formatNumber, displayLocale } from "../i18n";
  import { centredDash } from "./dash";
  import ShapeCapSelect from "./ShapeCapSelect.svelte";
  import type { ShapeCap, StrokePattern } from "../model";
  import { MAX_PATTERN_SPACING, MIN_PATTERN_SPACING } from "../ink/pattern";
  import { colorName, MM_PER_PT } from "../settings";
  import { patternDashArray } from "../shape/geometry";
  import type { ShapeKind } from "../shape/geometry";
  import type { PaletteDock } from "./palette";
  import StepSlider from "./StepSlider.svelte";

  let {
    dock,
    kind,
    fill,
    constrain,
    endSnap,
    drawAndHold,
    minimumLineLengthPt = 6,
    onMinimumLineLengthChange,
    strokeColor,
    strokeWidthPt,
    pattern,
    spacing,
    endCap,
    onEndCapChange,
    onKindChange,
    onFillChange,
    onConstrainChange,
    onEndSnapChange,
    onDrawAndHoldChange,
    onPatternChange,
    onSpacingChange,
    onClose,
  }: {
    dock: PaletteDock;
    kind: ShapeKind;
    fill: boolean;
    constrain: boolean;
    endSnap: boolean;
    drawAndHold: boolean;
    minimumLineLengthPt?: number;
    onMinimumLineLengthChange?: (length: number) => void;
    strokeColor: string;
    strokeWidthPt: number;
    pattern: StrokePattern;
    spacing: number;
    endCap?: ShapeCap;
    onEndCapChange: (cap: ShapeCap) => void;
    onKindChange: (kind: ShapeKind) => void;
    onFillChange: (fill: boolean) => void;
    onConstrainChange: (constrain: boolean) => void;
    onEndSnapChange: (enabled: boolean) => void;
    onDrawAndHoldChange: (enabled: boolean) => void;
    onPatternChange: (pattern: StrokePattern) => void;
    onSpacingChange: (spacing: number) => void;
    onClose: () => void;
  } = $props();

  const PATTERNS: { id: StrokePattern; label: string; dasharray: number[] | null }[] = $derived([
    { id: "solid", label: $t("workspace.solid"), dasharray: null },
    { id: "dashed", label: $t("workspace.dashed"), dasharray: [10, 7] },
    { id: "dotted", label: $t("workspace.dotted"), dasharray: [0.01, 7] },
  ]);
  const previewWidth = $derived(Math.max(1.5, strokeWidthPt * 1.6));
  const previewDasharray = $derived(patternDashArray(pattern, previewWidth, spacing));

  const SHAPES: { kind: ShapeKind; label: string; hint: string }[] = $derived([
    { kind: "line", label: $t("workspace.line"), hint: $t("workspace.dragFromStartToEnd") },
    { kind: "rectangle", label: $t("workspace.rectangle"), hint: $t("workspace.dragOppositeCorners") },
    { kind: "ellipse", label: $t("workspace.ellipse"), hint: $t("workspace.lockProportionsForACircle") },
    { kind: "spline", label: $t("workspace.spline"), hint: $t("workspace.drawASmoothEditableCurve") },
  ]);

  const isClosed = $derived(kind === "rectangle" || kind === "ellipse");
  /// What the constraint does depends on what is being drawn, and it governs a promoted line
  /// whatever the tool is set to, so it is never inert.
  const constraintHint = $derived(
    kind === "line"
      ? $t("workspace.snapToAngles")
      : kind === "spline"
        ? $t("workspace.snapAPromotedLineToAngles")
        : $t("workspace.squareOrCircleAndLines"),
  );
  const widthLabel = $derived($t("workspace.mm2", { "value1": formatNumber(strokeWidthPt * MM_PER_PT, { minimumFractionDigits: 2, maximumFractionDigits: 2 }, $displayLocale) }));

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    onClose();
  }
</script>

{#snippet icon(shape: ShapeKind)}
  {#if shape === "line"}
    <path d="M5 18 19 6"></path><circle cx="5" cy="18" r="1.4"></circle><circle cx="19" cy="6" r="1.4"></circle>
  {:else if shape === "rectangle"}
    <rect x="4.5" y="5.5" width="15" height="13" rx="1.5"></rect>
  {:else if shape === "ellipse"}
    <ellipse cx="12" cy="12" rx="8" ry="6.5"></ellipse>
  {:else}
    <path d="M4 17C7 5 13 5 20 14"></path><circle cx="4" cy="17" r="1.3"></circle><circle cx="20" cy="14" r="1.3"></circle>
  {/if}
{/snippet}

{#snippet toggle(name: string, note: string, checked: boolean, disabled: boolean, change: () => void)}
  <div class:disabled class="row">
    <span class="row-name">{name}<span>{note}</span></span>
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={name}
      {disabled}
      class:on={checked}
      class="toggle"
      onclick={change}
    ><span></span></button>
  </div>
{/snippet}

<div
  class="shape-card"
 
  class:point-down={dock === "bottom"}
  class:point-up={dock === "top"}
  class:point-left={dock === "left"}
  class:point-right={dock === "right"}
  role="dialog"
  tabindex="-1"
  aria-label={$t("workspace.shapeSettings")}
  onkeydown={keydown}
>
  <span class="arrow" aria-hidden="true"></span>
  <header>
    <span class="name">{$t("workspace.shapes")}</span>
    <span class="meta">{widthLabel}</span>
    <button type="button" class="chrome" aria-label={$t("workspace.closeShapeSettings")} onclick={onClose}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"></path></svg>
    </button>
  </header>

  <div class="body">
    <div class="preview" style:--shape-colour={strokeColor}>
      <svg viewBox="0 0 250 54" aria-hidden="true">
        <path d="M22 38C66 5 91 46 130 25S196 7 228 29" fill="none" stroke={strokeColor} stroke-width={previewWidth} stroke-linecap="round" use:centredDash={previewDasharray}></path>
      </svg>
      <span>{$t("workspace.currentPenStroke", { "value1": colorName(strokeColor) })}</span>
    </div>

    <h3 class="group-heading">{$t("workspace.shapeGroupWhat")}</h3>
    <section>
      <span class="section-label">{$t("workspace.draw")}</span>
      <div class="shape-grid" role="radiogroup" aria-label={$t("workspace.shapeType")}>
        {#each SHAPES as shape (shape.kind)}
          <button
            type="button"
            role="radio"
            class:current={kind === shape.kind}
            aria-checked={kind === shape.kind}
            title={shape.hint}
            onclick={() => onKindChange(shape.kind)}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">{@render icon(shape.kind)}</svg>
            <span>{shape.label}</span>
          </button>
        {/each}
      </div>
    </section>

    <section>
      <span class="section-label">{$t("workspace.pattern")}</span>
      <div class="pattern-grid" role="radiogroup" aria-label={$t("workspace.linePattern")}>
        {#each PATTERNS as choice (choice.id)}
          <button
            type="button"
            role="radio"
            class:current={pattern === choice.id}
            aria-checked={pattern === choice.id}
            onclick={() => onPatternChange(choice.id)}
          >
            <svg viewBox="0 0 60 12" aria-hidden="true"><path d="M6 6H54" use:centredDash={choice.dasharray} /></svg>
            <span>{choice.label}</span>
          </button>
        {/each}
      </div>
      {#if pattern !== "solid"}
        <div class="spacing">
          <StepSlider name={$t("workspace.spacingCaption")} label={$t("workspace.patternSpacing")} value={spacing} min={MIN_PATTERN_SPACING} max={MAX_PATTERN_SPACING} step={0.05}
            valueText={`${Math.round(spacing * 100)}%`} onInput={onSpacingChange} />
        </div>
      {/if}
    </section>

    <section class="rows">
      {@render toggle(
        $t("workspace.fillClosedShapes"),
        $t("workspace.aQuietTintUsingTheStrokeColour"),
        fill,
        !isClosed,
        () => onFillChange(!fill),
      )}
    </section>

    {#if kind === "line"}
      <section>
        <ShapeCapSelect end="end" value={endCap} onChange={onEndCapChange} />
      </section>
    {/if}

    <h3 class="group-heading behaviour">{$t("workspace.shapeGroupBehaviour")}</h3>
    <section class="rows">
      {@render toggle(
        $t("workspace.keepProportions"),
        constraintHint,
        constrain,
        false,
        () => onConstrainChange(!constrain),
      )}
      {@render toggle(
        $t("workspace.snapEnds"),
        $t("workspace.snapEndsHint"),
        endSnap,
        false,
        () => onEndSnapChange(!endSnap),
      )}
      {@render toggle(
        $t("workspace.drawAndHold"),
        $t("workspace.promoteDeliberatePenMarksIntoShapes"),
        drawAndHold,
        false,
        () => onDrawAndHoldChange(!drawAndHold),
      )}
      {#if drawAndHold}
        <StepSlider name={$t("workspace.heldLineMinimum")} value={minimumLineLengthPt} min={4} max={96} step={1} log
          valueText={$t("workspace.mm2", { "value1": formatNumber(minimumLineLengthPt * MM_PER_PT, { minimumFractionDigits: 1, maximumFractionDigits: 1 }, $displayLocale) })} label={$t("workspace.minimumHeldLineLength")}
          spokenValue={$t("workspace.millimetres", { "value1": formatNumber(minimumLineLengthPt * MM_PER_PT, { minimumFractionDigits: 1, maximumFractionDigits: 1 }, $displayLocale) })}
          onInput={(next) => onMinimumLineLengthChange?.(next)} />
      {/if}
    </section>
  </div>
</div>

<style>
  .shape-card {
    position: relative;
    display: flex;
    width: 296px;
    max-height: min(520px, calc(100vh - 200px));
    flex-direction: column;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    box-shadow: var(--shadow-panel);
    color: var(--text);
  }

  .arrow { position: absolute; width: 10px; height: 10px; background: var(--panel); transform: rotate(45deg); }
  .point-down .arrow { bottom: -6px; left: clamp(12px, calc(var(--arrow, 148px) - 5px), 274px); border-right: 1px solid var(--edge); border-bottom: 1px solid var(--edge); }
  .point-up .arrow { top: -6px; left: clamp(12px, calc(var(--arrow, 148px) - 5px), 274px); border-top: 1px solid var(--edge); border-left: 1px solid var(--edge); }
  .point-left .arrow { top: clamp(12px, calc(var(--arrow, 150px) - 5px), calc(100% - 22px)); left: -6px; border-bottom: 1px solid var(--edge); border-left: 1px solid var(--edge); }
  .point-right .arrow { top: clamp(12px, calc(var(--arrow, 150px) - 5px), calc(100% - 22px)); right: -6px; border-top: 1px solid var(--edge); border-right: 1px solid var(--edge); }

  header { display: flex; height: var(--control); flex: none; align-items: center; margin-top: 4px; padding: 0 6px 0 12px; border-bottom: 1px solid var(--edge-soft); gap: 8px; }
  .name { flex: 1; font-size: var(--text-lg); font-weight: 600; line-height: 1.25; }
  .meta { color: var(--quiet); font-size: var(--text-sm); font-variant-numeric: tabular-nums; }
  .chrome { display: grid; width: var(--control-dense); height: var(--control-dense); padding: 0; border: 0; border-radius: var(--radius); background: transparent; color: var(--muted); cursor: pointer; place-items: center; }
  .chrome:hover { background: var(--wash); color: var(--text); }
  .chrome:active { background: var(--wash-strong); }
  .chrome svg { width: var(--icon-dense); height: var(--icon-dense); fill: none; stroke: currentColor; stroke-linecap: round; stroke-width: var(--stroke-dense); }

  .body { display: flex; min-height: 0; flex-direction: column; padding: 12px; gap: 12px; overflow-y: auto; }
  section { display: flex; flex-direction: column; gap: 8px; }
  .section-label { color: var(--muted); font-size: var(--text-sm); font-weight: 600; }

  /* Two groups: what is drawn, then how drawing behaves. */
  .group-heading { margin: 0; color: var(--text); font-size: var(--text-md); font-weight: 600; line-height: 1.4; }
  .group-heading.behaviour { margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--edge-soft); }

  .preview { position: relative; display: grid; height: 64px; flex: none; border-radius: var(--radius); background: var(--paper); color: #59616b; place-items: center; overflow: hidden; }
  .preview svg { position: absolute; inset: 0; width: 100%; height: 54px; }
  .preview path { stroke-linecap: round; }
  .preview span { position: absolute; right: 8px; bottom: 5px; font-size: var(--text-sm); }

  .shape-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .shape-grid button { display: flex; min-height: var(--control-touch); align-items: center; padding: 0 12px; border: 1px solid var(--edge); border-radius: var(--radius); background: transparent; color: var(--muted); cursor: pointer; gap: 8px; transition: background var(--fast) ease, border-color var(--fast) ease, color var(--fast) ease; }
  .shape-grid button:hover { background: var(--wash); border-color: var(--edge-strong); color: var(--text); }
  .shape-grid button:active { background: var(--wash-strong); }
  .shape-grid button.current { border-color: var(--accent-edge); background: var(--accent-fill); color: var(--text); font-weight: 600; }
  .shape-grid svg { width: var(--icon); height: var(--icon); flex: none; fill: none; stroke: currentColor; stroke-linecap: round; stroke-linejoin: round; stroke-width: var(--stroke); }
  .shape-grid svg circle { fill: currentColor; stroke: none; }
  .shape-grid button span { font-size: var(--text-md); }
  .pattern-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; }
  .pattern-grid button { display: grid; min-height: var(--control-touch); place-items: center; padding: 6px 4px; border: 1px solid var(--edge); border-radius: var(--radius); background: transparent; color: var(--muted); cursor: pointer; gap: 2px; font: inherit; font-size: var(--text-sm); transition: background var(--fast) ease, border-color var(--fast) ease; }
  .pattern-grid button:hover { background: var(--wash); border-color: var(--edge-strong); color: var(--text); }
  .pattern-grid button:active { background: var(--wash-strong); }
  .pattern-grid button.current { border-color: var(--accent-edge); background: var(--accent-fill); color: var(--text); font-weight: 600; }
  .pattern-grid button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  .spacing { margin-top: 4px; }
  .pattern-grid svg { width: 100%; height: 12px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; }

  .rows { gap: 0; }
  .row { display: flex; min-height: var(--control-touch); align-items: center; justify-content: space-between; gap: 12px; }
  .row + .row { border-top: 1px solid var(--edge-soft); }
  .row.disabled { opacity: var(--disabled); }
  .row-name { display: flex; min-width: 0; flex-direction: column; font-size: var(--text-md); line-height: 1.4; gap: 2px; }
  .row-name span { color: var(--quiet); font-size: var(--text-sm); }
  .toggle { position: relative; width: 34px; height: 20px; flex: none; padding: 0; border: 0; border-radius: var(--radius-pill); background: var(--track); cursor: pointer; transition: background var(--fast) ease; }
  .toggle:hover:not(:disabled):not(.on) { background: var(--edge-strong); }
  .toggle:disabled { cursor: default; }
  .toggle span { position: absolute; top: 3px; left: 3px; width: 14px; height: 14px; border-radius: 50%; background: var(--muted); transition: transform var(--fast) ease, background var(--fast) ease; }
  .toggle.on { background: var(--blueprint); }
  .toggle.on span { background: var(--text); transform: translateX(14px); }

  .chrome:focus-visible,
  .shape-grid button:focus-visible,
  .toggle:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }

  @media (prefers-reduced-motion: reduce) {
    .shape-grid button, .pattern-grid button, .toggle, .toggle span { transition: none; }
  }
</style>
