// Starts the app and controls it through the web view's debugging port.
// Needs: cargo build --release -p ree-cord-app --features test-driver

import { spawn } from "node:child_process";
import { existsSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import path from "node:path";

export const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

export async function until(what, check, ms = 10000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const value = await check();
    if (value) return value;
    await wait(20);
  }
  throw new Error(`waited too long for: ${what}`);
}

const checks = [];
export function check(text, passed) {
  checks.push(passed);
  console.log(passed ? "PASS" : "FAIL", text);
}
export function finish() {
  process.exitCode = checks.every(Boolean) ? 0 : 1;
}

class Page {
  #id = 0;
  #waiting = new Map();

  static async connect(target) {
    const page = new Page();
    page.socket = new WebSocket(target.webSocketDebuggerUrl);
    page.socket.onmessage = ({ data }) => {
      const { id, result, error } = JSON.parse(data);
      const waiting = page.#waiting.get(id);
      page.#waiting.delete(id);
      if (error) waiting?.reject(new Error(error.message));
      else waiting?.resolve(result);
    };
    await new Promise((resolve, reject) => {
      page.socket.onopen = resolve;
      page.socket.onerror = reject;
    });
    return page;
  }

  send(method, params = {}) {
    const id = ++this.#id;
    this.socket.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.#waiting.set(id, { resolve, reject }));
  }

  /** Runs `code` (a function, with JSON arguments) in the page. */
  async run(code, ...args) {
    const expression = `(${code})(${args.map((arg) => JSON.stringify(arg)).join(",")})`;
    const options = { awaitPromise: true, returnByValue: true, userGesture: true };
    const reply = await this.send("Runtime.evaluate", { expression, ...options });
    const problem = reply.exceptionDetails;
    if (problem) throw new Error(problem.exception?.description ?? problem.text);
    return reply.result.value;
  }

  text = () => this.run(() => document.body.innerText);

  async screenshot(file) {
    const { data } = await this.send("Page.captureScreenshot");
    writeFileSync(file, Buffer.from(data, "base64"));
  }

  mouse(type, x, y, clickCount = 1) {
    const buttons = type === "mouseReleased" ? 0 : 1;
    const params = { type, x, y, button: "left", buttons, clickCount };
    return this.send("Input.dispatchMouseEvent", params);
  }

  /** Middle of an element, found by CSS selector and optionally its text. */
  async find(selector, text = "") {
    return until(`${selector} ${text}`, () =>
      this.run(
        (selector, text) => {
          const found = [...document.querySelectorAll(selector)];
          const box = found.find((e) => e.innerText?.includes(text) || !text);
          if (!box) return undefined;
          box.scrollIntoView({ block: "nearest" });
          const { x, y, width, height } = box.getBoundingClientRect();
          return { x: x + width / 2, y: y + height / 2, left: x, top: y, width, height };
        },
        selector,
        text,
      ),
    );
  }

  async click(selector, text) {
    const { x, y } = await this.find(selector, text);
    await this.mouse("mousePressed", x, y);
    await this.mouse("mouseReleased", x, y);
  }

  async doubleClick(x, y) {
    for (const count of [1, 2]) {
      await this.mouse("mousePressed", x, y, count);
      await this.mouse("mouseReleased", x, y, count);
    }
  }

  async drag(x, y, toX, toY = y, steps = 10) {
    await this.mouse("mousePressed", x, y);
    for (let i = 1; i <= steps; i++) {
      await this.mouse("mouseMoved", x + ((toX - x) * i) / steps, y + ((toY - y) * i) / steps);
    }
    await this.mouse("mouseReleased", toX, toY);
  }

  async key(key, code, number, modifiers = 0, text) {
    const params = { key, code, windowsVirtualKeyCode: number, modifiers };
    await this.send("Input.dispatchKeyEvent", { type: "keyDown", text, ...params });
    await this.send("Input.dispatchKeyEvent", { type: "keyUp", ...params });
  }
}

export async function start(args, env = {}) {
  const port = await new Promise((resolve) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
  const exe = path.resolve("target/release/ree-cord-app.exe");
  if (!existsSync(exe)) throw new Error("build the app first");
  const process = spawn(exe, args, {
    stdio: "ignore",
    env: {
      ...globalThis.process.env,
      REE_CORD_TEST_PORT: port,
      ...env,
    },
  });
  const closed = new Promise((resolve) => process.on("exit", resolve));
  const app = { process, closed };
  try {
    await until("both windows", async () => {
      const list = await fetch(`http://127.0.0.1:${port}/json`).catch(() => undefined);
      const targets = (await list?.json())?.filter((target) => target.type === "page") ?? [];
      if (targets.length < 2) return false;
      for (const target of targets) {
        const page = await Page.connect(target);
        const isBar = await until("content", () =>
          page.run(() => document.body?.children.length && String(!!document.querySelector(".bar"))),
        );
        app[isBar === "true" ? "bar" : "main"] = page;
      }
      return app.bar && app.main;
    }, 20000);
  } catch (problem) {
    process.kill();
    throw problem;
  }
  app.stop = async () => {
    process.kill();
    await closed;
  };
  return app;
}
