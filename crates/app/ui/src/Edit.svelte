<script lang="ts">
  import { onMount } from "svelte";
  import { Editor } from "./editor.svelte";
  import ExportDialog from "./ExportDialog.svelte";
  import Look from "./Look.svelte";
  import { clock } from "./time";
  import Timeline from "./Timeline.svelte";
  import type { Opened } from "./types";

  let { info, note, onclose }: { info: Opened; note: string; onclose: () => void } = $props();
  // Another recording gets a new component, so these never change.
  // svelte-ignore state_referenced_locally
  const editor = new Editor(info);
  Object.assign(window, { editor }); // for the test scripts
  let canvas: HTMLCanvasElement;
  let exporting = $state(false);

  onMount(() => {
    editor.open(canvas).catch((problem) => {
      editor.error = problem instanceof Error ? problem.message : String(problem);
    });
    return () => editor.close();
  });

  async function back() {
    await editor.saved();
    if (!editor.error) onclose();
  }

  function remove() {
    const { selected } = editor;
    if (selected === undefined) return;
    editor.change({ edits: { zooms: editor.zooms.toSpliced(selected, 1) } });
    editor.commit();
    editor.selected = undefined;
  }

  function onkeydown(event: KeyboardEvent) {
    if (exporting) return;
    const key = event.key.toLowerCase();
    if (event.ctrlKey && key === "z" && !event.shiftKey) editor.undo();
    else if (event.ctrlKey && (key === "y" || key === "z")) editor.redo();
    else if (key === "delete") remove();
    else if (key === " ") {
      const target = event.target as HTMLElement;
      if (target.closest("button:not(.zoom), input[type=color]")) return;
      if (!event.repeat) editor.toggle();
    } else return;
    event.preventDefault();
  }
</script>

<svelte:window {onkeydown} />

<main>
  <header>
    <button onclick={back}>← Recordings</button>
    <h1>{info.name}</h1>
  </header>
  {#if editor.error || note}
    <p role="alert">
      <span>{editor.error || note}</span>
      <button onclick={() => ((editor.error = ""), (note = ""))}>OK</button>
    </p>
  {/if}
  <div class="middle">
    <canvas
      bind:this={canvas}
      width={info.settings.frame.width}
      height={info.settings.frame.height}
    ></canvas>
    <Look {editor} onremove={remove} />
  </div>
  <div class="controls">
    <button class="play" onclick={() => editor.toggle()} disabled={!editor.preview}>
      {editor.playing ? "Pause" : "Play"}
    </button>
    <span class="time">{clock(editor.time, true)} / {clock(info.duration, true)}</span>
    <span class="space"></span>
    <button onclick={() => editor.undo()} disabled={!editor.canUndo}>Undo</button>
    <button onclick={() => editor.redo()} disabled={!editor.canRedo}>Redo</button>
    <button class="primary" onclick={() => (exporting = true)} disabled={!editor.preview}>
      Export
    </button>
  </div>
  <Timeline {editor} />
</main>
{#if exporting}<ExportDialog {editor} onclose={() => (exporting = false)} />{/if}

<style>
  main {
    height: 100vh;
    padding: 12px 16px 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  header,
  .controls,
  p {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  h1 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  p {
    margin: 0;
    padding: 8px 12px;
    border-radius: 7px;
    background: #4a2523;
    white-space: pre-wrap;
    user-select: text;
  }
  p span {
    flex: 1;
  }
  .middle {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 16px;
  }
  canvas {
    flex: 1;
    min-width: 0;
    height: 100%;
    object-fit: contain;
  }
  .play {
    width: 80px;
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  .space {
    flex: 1;
  }
</style>
