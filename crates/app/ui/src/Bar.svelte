<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { clock } from "./time";

  type Status =
    | { state: "starting" | "saving" }
    | { state: "recording"; seconds: number; shortcut: string | null };

  let status = $state.raw<Status>({ state: "starting" });

  onMount(() => {
    const listening = listen<Status>("status", (event) => (status = event.payload));
    return () => listening.then((stop) => stop());
  });
</script>

<div class="bar" data-tauri-drag-region>
  {#if status.state === "recording"}
    <i></i>
    <span class="time">{clock(status.seconds)}</span>
    <span class="hint">{status.shortcut ?? ""}</span>
  {:else}
    <span class="hint">{status.state === "saving" ? "Saving…" : "Starting…"}</span>
  {/if}
  <button onclick={() => invoke("stop_recording")} disabled={status.state !== "recording"}>
    Stop
  </button>
</div>

<style>
  .bar {
    height: 100vh;
    padding: 0 10px 0 16px;
    display: flex;
    align-items: center;
    gap: 10px;
    overflow: hidden;
  }
  /* Only the bar itself and the button react to the mouse. */
  i,
  span {
    pointer-events: none;
  }
  i {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: var(--record);
  }
  .time {
    font-size: 16px;
    font-variant-numeric: tabular-nums;
  }
  .hint {
    color: var(--quiet);
  }
  button {
    margin-left: auto;
  }
</style>
