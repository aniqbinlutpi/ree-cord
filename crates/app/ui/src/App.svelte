<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import Edit from "./Edit.svelte";
  import Start from "./Start.svelte";
  import type { Opened } from "./types";

  let opened = $state.raw<Opened>();
  let message = $state("");

  onMount(async () => {
    const path = await invoke<string | null>("first_recording");
    if (path) await open(path);
  });

  async function open(path: string, note = "") {
    message = note;
    try {
      opened = await invoke<Opened>("open", { path });
    } catch (problem) {
      message = String(problem);
    }
  }
</script>

{#if opened}
  {#key opened}
    <Edit info={opened} note={message} onclose={() => ((opened = undefined), (message = ""))} />
  {/key}
{:else}
  <Start {message} onopen={open} />
{/if}
