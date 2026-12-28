<script lang="ts">
  import type { Editor } from "./editor.svelte";

  let {
    editor,
    level,
    point,
    onpick,
  }: {
    editor: Editor;
    level: number;
    point: { x: number; y: number };
    onpick: (x: number, y: number) => void;
  } = $props();

  let canvas: HTMLCanvasElement;
  // Never replaced while this component exists.
  // svelte-ignore state_referenced_locally
  const [width, height] = editor.info.screen;
  let box = $derived({
    size: 100 / level,
    left: edge(point.x / width, level),
    top: edge(point.y / height, level),
  });

  /** Where the view starts, in percent. It never leaves the screen. */
  function edge(center: number, level: number) {
    return Math.max(0, Math.min(center - 0.5 / level, 1 - 1 / level)) * 100;
  }

  $effect(() => {
    void editor.index; // draw again for every new frame
    const video = editor.preview?.video;
    if (video) canvas.getContext("2d")!.drawImage(video, 0, 0, canvas.width, canvas.height);
  });

  function pick(event: PointerEvent) {
    const area = canvas.getBoundingClientRect();
    const share = (value: number) => Math.max(0, Math.min(value, 1));
    onpick(
      share((event.clientX - area.left) / area.width) * width,
      share((event.clientY - area.top) / area.height) * height,
    );
  }
</script>

<div
  class="picker"
  role="presentation"
  onpointerdown={(event) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    pick(event);
  }}
  onpointermove={(event) => {
    if (event.currentTarget.hasPointerCapture(event.pointerId)) pick(event);
  }}
  onlostpointercapture={() => editor.commit()}
>
  <canvas bind:this={canvas} width="448" height={Math.round((448 * height) / width)}></canvas>
  <div
    class="view"
    style:left="{box.left}%"
    style:top="{box.top}%"
    style:width="{box.size}%"
    style:height="{box.size}%"
  ></div>
</div>
<small>Drag on the picture to choose what to show.</small>

<style>
  .picker {
    position: relative;
    overflow: hidden;
    border-radius: 6px;
    cursor: crosshair;
    touch-action: none;
  }
  canvas {
    width: 100%;
    display: block;
  }
  .view {
    position: absolute;
    border: 2px solid #fff;
    border-radius: 3px;
    box-shadow: 0 0 0 999px #0008;
    pointer-events: none;
  }
  small {
    color: var(--quiet);
  }
</style>
