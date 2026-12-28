// Plays a recording and draws it with the same shader as the export.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import shader from "../../../render/src/scene.wgsl?raw";

export interface Info {
  screen: [number, number];
  output: [number, number];
  fps: number;
  test: boolean;
}

/** Numbers per frame; must match `Scene` in `gpu.rs`. */
const SCENE_FLOATS = 24;
const FORMAT = "rgba8unorm";

export class Preview {
  readonly video = document.createElement("video");
  /** Called after each new video frame has been drawn. */
  onframe: (index: number) => void = () => {};
  /** Frame on display. */
  index = 0;

  private constructor(
    readonly info: Info,
    private scenes: Float32Array<ArrayBuffer>,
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

  static async open(canvas: HTMLCanvasElement, onerror: (message: string) => void) {
    const [info, scenes] = await Promise.all([
      invoke<Info>("info"),
      invoke<ArrayBuffer>("scenes").then((bytes) => new Float32Array(bytes)),
    ]);
    const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
    if (!adapter) throw new Error("This computer's web view has no WebGPU support.");
    const device = await adapter.requestDevice();
    device.onuncapturederror = (event) => onerror(event.error.message);

    [canvas.width, canvas.height] = info.output;
    const context = canvas.getContext("webgpu")!;
    const usage = GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC;
    context.configure({ device, format: FORMAT, usage, alphaMode: "opaque" });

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
    await preview.load();
    return preview;
  }

  private async load() {
    const { video } = this;
    video.muted = true;
    video.preload = "auto";
    video.crossOrigin = "anonymous";
    video.src = convertFileSrc("screen.mp4", "recording");
    const first = new Promise<void>((resolve, reject) => {
      video.onerror = () => reject(new Error(video.error?.message || "The video cannot be read."));
      const next = (_: number, frame: VideoFrameCallbackMetadata) => {
        this.index = Math.min(Math.round(frame.mediaTime * this.info.fps), this.frames - 1);
        this.upload();
        this.draw();
        this.onframe(this.index);
        resolve();
        video.requestVideoFrameCallback(next);
      };
      video.requestVideoFrameCallback(next);
    });
    await first;
  }

  private upload() {
    this.device.queue.copyExternalImageToTexture(
      { source: this.video },
      { texture: this.screen },
      this.info.screen,
    );
  }

  private draw(): GPUTexture {
    const { device } = this;
    const at = this.index * SCENE_FLOATS;
    device.queue.writeBuffer(this.uniforms, 0, this.scenes, at, SCENE_FLOATS);
    const target = this.context.getCurrentTexture();
    const commands = device.createCommandEncoder();
    const pass = commands.beginRenderPass({
      colorAttachments: [{ view: target.createView(), loadOp: "clear", storeOp: "store" }],
    });
    pass.setPipeline(this.pipeline);
    pass.setBindGroup(0, this.bindings);
    pass.draw(3);
    pass.end();
    device.queue.submit([commands.finish()]);
    return target;
  }

  /** Where the cursor tip is drawn in a frame, in output pixels. */
  cursor(index: number): number[] {
    const at = index * SCENE_FLOATS + 8;
    return [...this.scenes.subarray(at, at + 2)];
  }

  /** Shows a frame while paused. */
  seek(index: number) {
    // Aim at the middle of the frame, so rounding cannot pick a neighbour.
    this.video.currentTime = (index + 0.5) / this.info.fps;
  }

  /** The pixels on display (RGBA), for the self-test. */
  async pixels(): Promise<Uint8Array> {
    const [width, height] = this.info.output;
    const stride = Math.ceil((width * 4) / 256) * 256;
    const usage = GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ;
    const buffer = this.device.createBuffer({ size: stride * height, usage });
    const texture = this.draw();
    const commands = this.device.createCommandEncoder();
    commands.copyTextureToBuffer({ texture }, { buffer, bytesPerRow: stride }, [width, height]);
    this.device.queue.submit([commands.finish()]);
    await buffer.mapAsync(GPUMapMode.READ);
    const padded = new Uint8Array(buffer.getMappedRange());
    const pixels = new Uint8Array(width * 4 * height);
    for (let y = 0; y < height; y++) {
      pixels.set(padded.subarray(y * stride, y * stride + width * 4), y * width * 4);
    }
    buffer.destroy();
    return pixels;
  }
}
