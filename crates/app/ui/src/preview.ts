// Plays a recording and draws it with the same shader as the export.

import { convertFileSrc } from "@tauri-apps/api/core";
import shader from "../../../render/src/scene.wgsl?raw";
import type { Opened } from "./types";

/** Numbers per frame; must match `Scene` in `gpu.rs`. */
const SCENE_FLOATS = 24;
const FORMAT = "rgba8unorm";

export type Scenes = Float32Array<ArrayBuffer>;

export class Preview {
  readonly video = document.createElement("video");
  /** Called after each new video frame has been drawn. */
  onframe: (index: number) => void = () => {};
  /** Frame on display. */
  index = 0;
  private closed = false;

  private constructor(
    private info: Opened,
    private scenes: Scenes,
    private device: GPUDevice,
    private context: GPUCanvasContext,
    private pipeline: GPURenderPipeline,
    private screen: GPUTexture,
    private uniforms: GPUBuffer,
    private bindings: GPUBindGroup,
  ) {}

  get frames(): number {
    return this.scenes.length / SCENE_FLOATS;
  }

  static async open(
    canvas: HTMLCanvasElement,
    info: Opened,
    scenes: Scenes,
    onerror: (message: string) => void,
  ) {
    const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
    if (!adapter) throw new Error("This computer's web view has no WebGPU support.");
    const device = await adapter.requestDevice();
    device.onuncapturederror = (event) => onerror(event.error.message);
    device.lost.then((lost) => {
      if (lost.reason !== "destroyed") {
        onerror("The graphics card stopped responding. Open the recording again.");
      }
    });

    const context = canvas.getContext("webgpu")!;
    context.configure({ device, format: FORMAT, alphaMode: "opaque" });

    const module = device.createShaderModule({ code: shader });
    const pipeline = await device.createRenderPipelineAsync({
      layout: "auto",
      vertex: { module, entryPoint: "vertex" },
      fragment: { module, entryPoint: "fragment", targets: [{ format: FORMAT }] },
    });
    const screen = device.createTexture({
      size: info.screen,
      format: FORMAT,
      usage:
        GPUTextureUsage.TEXTURE_BINDING |
        GPUTextureUsage.COPY_DST |
        GPUTextureUsage.RENDER_ATTACHMENT,
    });
    const uniforms = device.createBuffer({
      size: SCENE_FLOATS * 4,
      usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
    });
    const bindings = device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0),
      entries: [
        { binding: 0, resource: { buffer: uniforms } },
        { binding: 1, resource: screen.createView() },
        {
          binding: 2,
          resource: device.createSampler({ magFilter: "linear", minFilter: "linear" }),
        },
      ],
    });

    const preview = new Preview(
      info, scenes, device, context, pipeline, screen, uniforms, bindings,
    );
    try {
      await preview.load();
    } catch (problem) {
      preview.close();
      throw problem;
    }
    return preview;
  }

  private async load() {
    const { video } = this;
    video.muted = true;
    video.preload = "auto";
    video.crossOrigin = "anonymous";
    video.src = convertFileSrc("screen.mp4", "recording");
    await new Promise<void>((resolve, reject) => {
      video.onerror = () => reject(new Error(video.error?.message || "The video cannot be read."));
      const next = (_: number, frame: VideoFrameCallbackMetadata) => {
        if (this.closed) return;
        this.index = Math.min(Math.round(frame.mediaTime * this.info.fps), this.frames - 1);
        this.device.queue.copyExternalImageToTexture(
          { source: video },
          { texture: this.screen },
          this.info.screen,
        );
        this.draw();
        this.onframe(this.index);
        resolve();
        video.requestVideoFrameCallback(next);
      };
      video.requestVideoFrameCallback(next);
    });
  }

  close() {
    this.closed = true;
    this.video.pause();
    this.video.removeAttribute("src");
    this.video.load(); // stops the download
    this.device.destroy();
  }

  /** Replaces calculated frames after an edit, starting at frame `from`. */
  setScenes(scenes: Scenes, from: number) {
    this.scenes.set(scenes, from * SCENE_FLOATS);
    this.draw();
  }

  private draw() {
    if (this.closed) return;
    const { device } = this;
    const at = this.index * SCENE_FLOATS;
    device.queue.writeBuffer(this.uniforms, 0, this.scenes, at, SCENE_FLOATS);
    const commands = device.createCommandEncoder();
    const view = this.context.getCurrentTexture().createView();
    const pass = commands.beginRenderPass({
      colorAttachments: [{ view, loadOp: "clear", storeOp: "store" }],
    });
    pass.setPipeline(this.pipeline);
    pass.setBindGroup(0, this.bindings);
    pass.draw(3);
    pass.end();
    device.queue.submit([commands.finish()]);
  }

  /** Shows a frame. */
  seek(index: number) {
    const frame = Math.max(0, Math.min(Math.round(index), this.frames - 1));
    // Aim at the middle of the frame, so rounding cannot pick a neighbour.
    this.video.currentTime = (frame + 0.5) / this.info.fps;
  }

  /** The part of the recording that is visible: x, y, width, height from 0 to 1. */
  view(): [number, number, number, number] {
    const at = this.index * SCENE_FLOATS + 4;
    return [...this.scenes.subarray(at, at + 4)] as [number, number, number, number];
  }
}
