<script lang="ts">
  import type { Editor } from "./editor.svelte";
  import PointPicker from "./PointPicker.svelte";
  import type { Color, Settings, Zoom } from "./types";
  import { replace } from "./zooms";

  let { editor, onremove }: { editor: Editor; onremove: () => void } = $props();
  let settings = $derived(editor.doc.settings);
  let zoom = $derived(
    editor.selected === undefined ? undefined : editor.zooms[editor.selected],
  );

  const backgrounds: [string, [Color, Color]][] = [
    ["Sunset", [[94, 114, 235], [255, 145, 144]]],
    ["Ocean", [[33, 147, 176], [109, 213, 237]]],
    ["Forest", [[19, 78, 94], [113, 178, 128]]],
    ["Night", [[20, 30, 48], [36, 59, 85]]],
    ["Paper", [[245, 245, 247], [214, 216, 224]]],
    ["Black", [[0, 0, 0], [0, 0, 0]]],
  ];
  const hex = (color: Color) => `#${color.map((v) => v.toString(16).padStart(2, "0")).join("")}`;
  const parse = (text: string) =>
    [1, 3, 5].map((at) => parseInt(text.slice(at, at + 2), 16)) as Color;
  const gradient = ([from, to]: [Color, Color]) =>
    `linear-gradient(to bottom right, ${hex(from)}, ${hex(to)})`;

  function frame(change: Partial<Settings["frame"]>) {
    editor.change({ settings: { ...settings, frame: { ...settings.frame, ...change } } });
  }

  function setColor(index: 0 | 1, text: string) {
    const background = [...settings.frame.background] as [Color, Color];
    background[index] = parse(text);
    frame({ background });
  }

  function changeZoom(change: Partial<Zoom>) {
    editor.change({ edits: { zooms: replace(editor.zooms, editor.selected!, change) } });
  }

  /** Starts with the point that the preview shows now. */
  function fix() {
    if (zoom?.target.kind === "fixed") return;
    const [x, y, w, h] = editor.preview?.view() ?? [0, 0, 1, 1];
    const [width, height] = editor.info.screen;
    changeZoom({ target: { kind: "fixed", x: (x + w / 2) * width, y: (y + h / 2) * height } });
    editor.commit();
  }
</script>

{#snippet slider(
  label: string,
  value: number,
  min: number,
  max: number,
  step: number,
  text: string,
  change: (value: number) => void,
)}
  <label>
    <span>{label}<output>{text}</output></span>
    <input
      type="range"
      {min}
      {max}
      {step}
      {value}
      oninput={(event) => change(event.currentTarget.valueAsNumber)}
      onchange={() => editor.commit()}
    />
  </label>
{/snippet}

<aside>
  {#if zoom}
    <h2>Selected zoom</h2>
    {@render slider("Level", zoom.level, 1, 4, 0.1, `${zoom.level.toFixed(1)}×`, (level) =>
      changeZoom({ level }),
    )}
    <div class="choice">
      <button
        aria-pressed={zoom.target.kind === "follow"}
        onclick={() => {
          changeZoom({ target: { kind: "follow" } });
          editor.commit();
        }}
      >
        Follow cursor
      </button>
      <button aria-pressed={zoom.target.kind === "fixed"} onclick={fix}>Fixed point</button>
    </div>
    {#if zoom.target.kind === "fixed"}
      <PointPicker
        {editor}
        level={zoom.level}
        point={zoom.target}
        onpick={(x, y) => changeZoom({ target: { kind: "fixed", x, y } })}
      />
    {/if}
    <button onclick={onremove}>Delete zoom</button>
    <hr />
  {/if}

  <h2>Look</h2>
  <div class="backgrounds" role="group" aria-label="Background">
    {#each backgrounds as [name, colors] (name)}
      <button
        title={name}
        aria-label={name}
        aria-pressed={JSON.stringify(colors) === JSON.stringify(settings.frame.background)}
        style:background={gradient(colors)}
        onclick={() => {
          frame({ background: colors });
          editor.commit();
        }}
      ></button>
    {/each}
  </div>
  <div class="colors">
    Colours
    {#each [0, 1] as const as index (index)}
      <input
        type="color"
        aria-label={index ? "Bottom right colour" : "Top left colour"}
        value={hex(settings.frame.background[index])}
        oninput={(event) => setColor(index, event.currentTarget.value)}
        onchange={() => editor.commit()}
      />
    {/each}
  </div>
  {@render slider("Padding", settings.frame.padding, 0, 0.2, 0.005,
    `${Math.round(settings.frame.padding * 100)}%`, (padding) => frame({ padding }))}
  {@render slider("Corners", settings.frame.radius, 0, 0.06, 0.001,
    `${Math.round(settings.frame.radius * settings.frame.height)} px`, (radius) => frame({ radius }))}
  {@render slider("Cursor size", settings.cursor.size, 0.5, 4, 0.1,
    `${settings.cursor.size.toFixed(1)}×`, (size) =>
      editor.change({ settings: { ...settings, cursor: { ...settings.cursor, size } } }))}
  {@render slider(editor.doc.edits.zooms ? "Level for new zooms" : "Zoom level",
    settings.zoom.level, 1, 4, 0.1, `${settings.zoom.level.toFixed(1)}×`, (level) =>
      editor.change({ settings: { ...settings, zoom: { ...settings.zoom, level } } }))}
</aside>

<style>
  aside {
    width: 252px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow-y: auto;
    border-radius: 10px;
    background: var(--panel);
  }
  aside > :global(*) {
    flex-shrink: 0;
  }
  h2 {
    margin: 0;
    font-size: 14px;
  }
  hr {
    width: 100%;
    margin: 0;
    border: 0;
    border-top: 1px solid var(--line);
  }
  label span {
    display: flex;
    justify-content: space-between;
  }
  output {
    color: var(--quiet);
    font-variant-numeric: tabular-nums;
  }
  label input {
    width: 100%;
    margin: 6px 0 0;
  }
  .choice,
  .colors {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .choice button {
    flex: 1;
    padding: 7px 4px;
  }
  button[aria-pressed="true"] {
    border-color: var(--accent);
    background: #3a4175;
  }
  .backgrounds {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    gap: 6px;
  }
  .backgrounds button {
    height: 30px;
    padding: 0;
  }
  .backgrounds button[aria-pressed="true"] {
    outline: 2px solid #fff;
  }
  .colors input {
    width: 44px;
    height: 26px;
    padding: 0;
    border: 0;
    background: none;
  }
  .colors input:first-of-type {
    margin-left: auto;
  }
</style>
