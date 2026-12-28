<script lang="ts">
  import { onMount } from "svelte";
  import { Preview } from "./preview";
  import { runTest } from "./selftest";

  let canvas: HTMLCanvasElement;
  let preview = $state.raw<Preview>();
  let index = $state(0);
  let playing = $state(false);
  let error = $state("");

  onMount(async () => {
    try {
      const opened = await Preview.open(canvas, (message) => (error = message));
      opened.onframe = (frame) => (index = frame);
      opened.video.onplay = () => (playing = true);
      opened.video.onpause = () => (playing = false);
      preview = opened;
    } catch (problem) {
      error = problem instanceof Error ? problem.message : String(problem);
    }
    await runTest(preview, () => error);
  });

  function toggle() {
    if (playing) preview?.video.pause();
    else preview?.video.play().catch((problem) => (error = String(problem)));
  }

  function time(frame: number) {
    const seconds = frame / (preview?.info.fps ?? 60);
    return `${Math.floor(seconds / 60)}:${(seconds % 60).toFixed(1).padStart(4, "0")}`;
  }
</script>

<main>
  {#if error}<p role="alert">{error}</p>{/if}
  <canvas bind:this={canvas}></canvas>
  <div class="controls">
    <button onclick={toggle} disabled={!preview}>{playing ? "Pause" : "Play"}</button>
    <input
      type="range"
      aria-label="Position"
      min="0"
      max={(preview?.frames ?? 1) - 1}
      value={index}
      disabled={!preview}
      oninput={(event) => preview?.seek(event.currentTarget.valueAsNumber)}
    />
    <span>{time(index)} / {time(preview?.frames ?? 0)}</span>
  </div>
</main>

<style>
  :global(body) {
    margin: 0;
    background: #17181c;
    color: #e8e8ea;
    font: 14px system-ui, sans-serif;
  }
  main {
    box-sizing: border-box;
    height: 100vh;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  canvas {
    flex: 1;
    min-height: 0;
    width: 100%;
    object-fit: contain;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  input {
    flex: 1;
  }
  button {
    width: 80px;
    padding: 6px;
  }
  span {
    font-variant-numeric: tabular-nums;
  }
</style>
