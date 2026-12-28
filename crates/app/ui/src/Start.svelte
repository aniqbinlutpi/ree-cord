<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { clock } from "./time";

  interface Listed {
    name: string;
    path: string;
    duration: number | null;
  }

  let { message, onopen }: { message: string; onopen: (path: string, note?: string) => void } =
    $props();
  let recordings = $state.raw<Listed[]>([]);
  let recording = $state(false);
  let error = $state("");

  onMount(list);

  async function list() {
    try {
      recordings = await invoke<Listed[]>("recordings");
    } catch (problem) {
      error = String(problem);
    }
  }

  async function record() {
    recording = true;
    error = "";
    try {
      const result = await invoke<{ path: string; ended_early: boolean; skipped: number }>(
        "record",
      );
      let note = "";
      if (result.ended_early) {
        note =
          "Recording stopped early, for example because the screen resolution changed. It is saved up to that point.";
      } else if (result.skipped > 0.5) {
        note = `This computer was too slow to record everything: ${result.skipped.toFixed(1)} s of frames were skipped, so movement may stutter. Closing other programs may help.`;
      }
      onopen(result.path, note);
    } catch (problem) {
      error = `Recording failed. ${problem}`;
      await list();
    }
    recording = false;
  }

  function choose(item: Listed) {
    if (item.duration !== null) onopen(item.path);
    else invoke("show_in_folder", { path: item.path }).catch((problem) => (error = `${problem}`));
  }
</script>

<main>
  <button class="record" onclick={record} disabled={recording}><i></i>Record</button>
  <p class="hint">Records your main screen, without sound.</p>
  {#if error || message}<p class="error" role="alert">{error || message}</p>{/if}

  <section>
    <h2>Recordings</h2>
    {#each recordings as item (item.path)}
      <button class="item" onclick={() => choose(item)}>
        <span>{item.name}</span>
        <span class="quiet">
          {item.duration === null
            ? "Interrupted: only the raw video was saved"
            : clock(item.duration)}
        </span>
      </button>
    {:else}
      <p class="quiet">Nothing here yet. Press Record to make your first one.</p>
    {/each}
  </section>
</main>

<style>
  main {
    height: 100vh;
    padding: 64px 24px 24px;
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .record {
    padding: 16px 34px;
    display: flex;
    align-items: center;
    gap: 12px;
    border-radius: 999px;
    font-size: 19px;
    font-weight: 600;
  }
  i {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: var(--record);
  }
  .hint,
  .quiet {
    color: var(--quiet);
  }
  .error {
    max-width: 640px;
    white-space: pre-wrap;
    user-select: text;
    color: #ff9d94;
  }
  section {
    width: min(640px, 100%);
    margin-top: 28px;
    min-height: 0;
    flex: 1;
    overflow-y: auto;
  }
  h2 {
    margin: 0 0 10px;
    font-size: 15px;
  }
  .item {
    width: 100%;
    margin-bottom: 6px;
    padding: 12px 14px;
    display: flex;
    justify-content: space-between;
    background: var(--panel);
    font-variant-numeric: tabular-nums;
  }
</style>
