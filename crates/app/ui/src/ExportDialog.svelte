<script lang="ts">
  import { Channel, invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import type { Editor } from "./editor.svelte";

  let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();
  let dialog: HTMLDialogElement;
  let step = $state<"choosing" | "working" | "cancelling" | "done" | "failed">("choosing");
  let done = $state(0);
  let path = $state("");
  let error = $state("");

  onMount(async () => {
    dialog.showModal();
    editor.preview?.video.pause();
    await editor.saved();
    try {
      const chosen = await invoke<string | null>("choose_output", { name: editor.info.name });
      if (!chosen) return onclose();
      path = chosen;
      step = "working";
      const progress = new Channel<number>((value) => (done = value));
      const finished = await invoke<boolean>("export", { out: path, ...editor.doc, progress });
      if (!finished) return onclose();
      step = "done";
    } catch (problem) {
      error = String(problem);
      step = "failed";
    }
  });

  function cancel() {
    step = "cancelling";
    void invoke("cancel_export");
  }

  async function show() {
    try {
      await invoke("show_in_folder", { path });
    } catch (problem) {
      error = String(problem);
      step = "failed";
    }
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={(event) => {
    event.preventDefault(); // Esc
    if (step === "working") cancel();
    else if (step === "done" || step === "failed") onclose();
  }}
>
  {#if step === "choosing"}
    <p>Choose where to save the video…</p>
  {:else if step === "done"}
    <p>Your video is ready.</p>
    <p class="path">{path}</p>
    <div>
      <button onclick={onclose}>Close</button>
      <button class="primary" onclick={show}>Show in folder</button>
    </div>
  {:else if step === "failed"}
    <p role="alert">The video was not exported. {error}</p>
    <div><button onclick={onclose}>Close</button></div>
  {:else}
    <p>{step === "cancelling" ? "Cancelling…" : `Exporting… ${Math.floor(done * 100)}%`}</p>
    <progress value={done}></progress>
    <div><button onclick={cancel} disabled={step === "cancelling"}>Cancel</button></div>
  {/if}
</dialog>

<style>
  dialog {
    width: 440px;
    padding: 20px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
    color: inherit;
  }
  dialog::backdrop {
    background: #0009;
  }
  p {
    margin: 0 0 14px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .path {
    color: var(--quiet);
  }
  progress {
    width: 100%;
    height: 8px;
    margin-bottom: 16px;
    accent-color: var(--accent);
  }
  div {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
