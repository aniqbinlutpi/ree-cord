<script lang="ts">
  import type { Editor } from "./editor.svelte";
  import type { Zoom } from "./types";
  import { add, drag, move, resize } from "./zooms";

  let { editor }: { editor: Editor } = $props();
  // Never replaced while this component exists.
  // svelte-ignore state_referenced_locally
  const { duration, clicks, fps } = editor.info;
  let track: HTMLElement;
  let scroller: HTMLElement;
  /** How many times wider than the window the timeline is. */
  let scale = $state(1);

  type Edge = "start" | "end";

  const percent = (time: number) => `${(time / duration) * 100}%`;

  function timeAt(x: number) {
    const box = track.getBoundingClientRect();
    return Math.max(0, Math.min((x - box.left) / box.width, 1)) * duration;
  }

  /** Follows the pointer until it is released. */
  function follow(event: PointerEvent, onmove: (time: number) => void, done?: () => void) {
    if (event.button !== 0) return;
    const element = event.currentTarget as HTMLElement;
    const from = event.clientX;
    let moved = false;
    element.setPointerCapture(event.pointerId);
    element.onpointermove = (event) => {
      // A small movement is still a click.
      moved ||= Math.abs(event.clientX - from) > 3;
      if (moved) onmove(timeAt(event.clientX));
    };
    element.onlostpointercapture = () => {
      element.onpointermove = element.onlostpointercapture = null;
      done?.();
    };
  }

  function scrub(event: PointerEvent) {
    editor.preview?.video.pause();
    editor.seek(timeAt(event.clientX));
    follow(event, (time) => editor.seek(time));
  }

  function dragZoom(event: PointerEvent, index: number, zoom: Zoom) {
    if (event.button !== 0) return;
    editor.selected = index;
    const zooms = editor.zooms;
    const from = timeAt(event.clientX);
    const edge = (event.target as HTMLElement).dataset.edge as Edge | undefined;
    follow(
      event,
      (time) => {
        const by = time - from;
        const changed = edge
          ? resize(zooms, index, edge, zoom[edge] + by, duration)
          : move(zooms, index, zoom.start + by, duration);
        editor.change({ edits: { zooms: changed } });
      },
      () => {
        editor.commit();
        // Show the selected zoom, so that changes to it are visible.
        const { start, end } = editor.zooms[index] ?? zoom;
        const outside = editor.time < start || editor.time >= end;
        if (outside && !editor.playing) editor.seek((start + end) / 2);
      },
    );
  }

  function addZoom(event: MouseEvent) {
    if (event.target !== event.currentTarget) return; // on an existing zoom
    const level = Math.max(editor.doc.settings.zoom.level, 1.1);
    const added = add(editor.zooms, timeAt(event.clientX), level, duration);
    if (!added) return;
    editor.change({ edits: { zooms: added.zooms } });
    editor.commit();
    editor.selected = added.index;
    editor.seek(timeAt(event.clientX));
  }

  function dragTrim(event: PointerEvent, edge: Edge) {
    const { trim } = editor;
    const from = timeAt(event.clientX);
    editor.preview?.video.pause();
    follow(
      event,
      (time) => {
        const changed = drag(trim, edge, trim[edge] + time - from, 0, duration);
        const whole = changed.start === 0 && changed.end === duration;
        editor.change({ edits: { trim: whole ? null : changed } });
        editor.seek(edge === "start" ? changed.start : changed.end - 1 / fps);
      },
      () => editor.commit(),
    );
  }

  /** Makes the timeline wider or narrower, keeping one place on screen still. */
  function stretch(factor: number, x?: number) {
    const time = x === undefined ? editor.time : timeAt(x);
    const at = x ?? scroller.getBoundingClientRect().left + scroller.clientWidth / 2;
    scale = Math.max(1, Math.min(scale * factor, Math.max(1, duration / 5)));
    requestAnimationFrame(() => {
      const box = track.getBoundingClientRect();
      scroller.scrollLeft += box.left + (time / duration) * box.width - at;
    });
  }

  function onwheel(event: WheelEvent) {
    if (!event.ctrlKey) return;
    event.preventDefault();
    stretch(event.deltaY < 0 ? 1.25 : 0.8, event.clientX);
  }
</script>

<div class="tools">
  <span>Double-click the zoom row to add a zoom. Drag a zoom or its edges to change it.</span>
  {#if editor.doc.edits.zooms}
    <button
      onclick={() => {
        editor.change({ edits: { zooms: null } });
        editor.commit();
        editor.selected = undefined;
      }}
    >
      Reset to automatic
    </button>
  {/if}
  <button aria-label="Shrink timeline" onclick={() => stretch(1 / 1.5)} disabled={scale <= 1}>
    −
  </button>
  <button
    aria-label="Stretch timeline"
    onclick={() => stretch(1.5)}
    disabled={scale >= duration / 5}
  >
    +
  </button>
</div>
<div class="timeline">
  <div class="labels"><span>Clicks</span><span>Zooms</span><span>Trim</span></div>
  <div class="scroller" bind:this={scroller} {onwheel}>
    <div class="track" bind:this={track} style:width="{scale * 100}%">
      <!-- The slider below does the same for the keyboard. -->
      <div class="row clicks" role="presentation" onpointerdown={scrub}>
        {#each clicks as click (click)}<i style:left={percent(click)}></i>{/each}
      </div>
      <div class="row zooms" role="presentation" ondblclick={addZoom}>
        {#each editor.zooms as zoom, index (index)}
          <button
            class={["zoom", editor.selected === index && "selected"]}
            style:left={percent(zoom.start)}
            style:width={percent(zoom.end - zoom.start)}
            onpointerdown={(event) => dragZoom(event, index, zoom)}
            onfocus={(event) => {
              if (event.currentTarget.matches(":focus-visible")) editor.selected = index;
            }}
          >
            <span data-edge="start"></span>
            {zoom.level.toFixed(1)}×
            <span data-edge="end"></span>
          </button>
        {/each}
      </div>
      <div class="row trim">
        <div
          class="kept"
          style:left={percent(editor.trim.start)}
          style:width={percent(editor.trim.end - editor.trim.start)}
        >
          {#each ["start", "end"] as const as edge (edge)}
            <span
              class={edge}
              role="presentation"
              onpointerdown={(event) => dragTrim(event, edge)}
            ></span>
          {/each}
        </div>
      </div>
      <div class="cut" style:left="0" style:width={percent(editor.trim.start)}></div>
      <div class="cut" style:right="0" style:left={percent(editor.trim.end)}></div>
      <div class="playhead" style:left={percent(editor.time)}></div>
      <input
        type="range"
        aria-label="Position"
        min="0"
        max={Math.max(0, Math.round(duration * fps) - 1)}
        value={editor.index}
        oninput={(event) => editor.seek((event.currentTarget.valueAsNumber + 0.5) / fps)}
      />
    </div>
  </div>
</div>

<style>
  .tools,
  .timeline {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tools {
    height: 26px;
    color: var(--quiet);
    font-size: 13px;
  }
  .tools span {
    flex: 1;
  }
  .tools button {
    padding: 3px 10px;
    color: var(--text);
  }
  .labels {
    width: 48px;
    align-self: flex-start;
    color: var(--quiet);
    font-size: 13px;
  }
  .labels span {
    height: 34px;
    margin-bottom: 4px;
    display: flex;
    align-items: center;
  }
  .scroller {
    flex: 1;
    min-width: 0;
    overflow-x: auto;
    overflow-y: hidden;
  }
  .track {
    position: relative;
  }
  .row {
    position: relative;
    height: 34px;
    margin-bottom: 4px;
    border-radius: 6px;
    background: var(--panel);
  }
  .clicks i {
    position: absolute;
    top: 13px;
    width: 8px;
    height: 8px;
    margin-left: -4px;
    border-radius: 50%;
    background: var(--quiet);
  }
  .zoom {
    position: absolute;
    height: 100%;
    padding: 0;
    overflow: hidden;
    border-color: #6f80f5;
    background: #4453b8;
    font-size: 12px;
    cursor: grab;
    touch-action: none;
  }
  .zoom:hover {
    background: #5060cc;
  }
  .zoom.selected {
    border-color: #fff;
    background: #5f70ea;
  }
  .zoom span {
    position: absolute;
    top: 0;
    bottom: 0;
    width: min(9px, 30%);
    cursor: ew-resize;
  }
  .zoom span:first-child {
    left: 0;
  }
  .zoom span:last-child {
    right: 0;
  }
  .kept {
    position: absolute;
    height: 100%;
    border-radius: 6px;
    background: #3a3c46;
  }
  .kept span {
    position: absolute;
    z-index: 2;
    top: 0;
    bottom: 0;
    width: 12px;
    border-radius: 6px;
    background: #9b9da8;
    cursor: ew-resize;
    touch-action: none;
  }
  .kept .start {
    left: 0;
  }
  .kept .end {
    right: 0;
  }
  .cut {
    position: absolute;
    top: 0;
    height: 72px;
    background: #17181ca8;
    pointer-events: none;
  }
  .playhead {
    position: absolute;
    z-index: 1;
    top: 0;
    width: 2px;
    height: 110px;
    margin-left: -1px;
    background: #fff;
    pointer-events: none;
  }
  input {
    width: 100%;
    margin: 4px 0;
    display: block;
  }
</style>
