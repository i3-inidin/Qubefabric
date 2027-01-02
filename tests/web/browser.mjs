// Drives a real browser through its debugging connection, without any package.
import { spawn } from "node:child_process";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";

const PROGRAMS = ["google-chrome", "chromium", "chromium-browser"];
const PATIENCE = 20_000;

/** Repeats a question until its answer is not empty. */
export async function eventually(what, question, patience = PATIENCE) {
  const end = Date.now() + patience;
  for (;;) {
    const answer = await question().catch(() => undefined);
    if (answer) return answer;
    if (Date.now() > end) throw new Error(`waited in vain: ${what}`);
    await pause(100);
  }
}

async function launch(folder) {
  const flags = [
    "--headless=new",
    "--no-sandbox",
    "--no-first-run",
    "--disable-gpu",
    "--remote-debugging-port=0",
    `--user-data-dir=${folder}`,
    "--window-size=1200,900",
    // The service of outside.mjs has a certificate that nobody vouches for.
    `--ignore-certificate-errors-spki-list=${process.env.BROWSER_TRUSTS ?? ""}`,
    "about:blank",
  ];
  for (const program of PROGRAMS) {
    const child = spawn(program, flags, { stdio: "ignore" });
    if (await new Promise((done) => {
      child.once("spawn", () => done(true));
      child.once("error", () => done(false));
    })) return child;
  }
  throw new Error("there is no Chrome or Chromium");
}

/** One page with a passkey device of its own. */
export class Page {
  #child;
  #socket;
  #session;
  #number = 0;
  #open = new Map();
  problems = [];

  static async start() {
    const page = new Page();
    const folder = await mkdtemp(join(tmpdir(), "browser-"));
    page.#child = await launch(folder);
    const file = join(folder, "DevToolsActivePort");
    const text = await eventually("the browser starts", () => readFile(file, "utf8"), 90_000);
    const [port, path] = text.split("\n");
    page.#socket = new WebSocket(`ws://127.0.0.1:${port}${path}`);
    await new Promise((done, fail) => {
      page.#socket.addEventListener("open", done);
      page.#socket.addEventListener("error", fail);
    });
    page.#socket.addEventListener("message", ({ data }) => page.#receive(JSON.parse(data)));
    const { targetId } = await page.call("Target.createTarget", { url: "about:blank" });
    const attached = await page.call("Target.attachToTarget", { targetId, flatten: true });
    page.#session = attached.sessionId;
    for (const part of ["Page", "Runtime", "Log", "WebAuthn"]) await page.call(`${part}.enable`);
    await page.call("WebAuthn.addVirtualAuthenticator", {
      options: {
        protocol: "ctap2",
        transport: "internal",
        hasResidentKey: true,
        hasUserVerification: true,
        isUserVerified: true,
        automaticPresenceSimulation: true,
      },
    });
    return page;
  }

  #receive(message) {
    if (message.method === "Runtime.exceptionThrown") {
      this.problems.push(message.params.exceptionDetails.exception?.description);
    }
    if (message.method === "Log.entryAdded" && message.params.entry.level === "error") {
      this.problems.push(message.params.entry.text);
    }
    const open = this.#open.get(message.id);
    if (!open) return;
    this.#open.delete(message.id);
    if (message.error) open.fail(new Error(message.error.message));
    else open.done(message.result);
  }

  call(method, params = {}) {
    this.#number += 1;
    const id = this.#number;
    this.#socket.send(JSON.stringify({ id, method, params, sessionId: this.#session }));
    return new Promise((done, fail) => this.#open.set(id, { done, fail }));
  }

  async go(url) {
    await this.call("Page.navigate", { url });
  }

  /** Runs a function in the page. */
  async run(work, ...values) {
    const words = values.map((value) => JSON.stringify(value)).join(", ");
    const { result, exceptionDetails } = await this.call("Runtime.evaluate", {
      expression: `(${work})(${words})`,
      awaitPromise: true,
      returnByValue: true,
      userGesture: true,
    });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description);
    return result.value;
  }

  /** Waits for a text that somebody can see. */
  sees(text, patience) {
    const look = (wanted) => document.body?.innerText.includes(wanted);
    return eventually(`"${text}" on the page`, () => this.run(look, text), patience);
  }

  /** Presses the first button or link with this name, in a dialog if one is open. */
  press(name, patience) {
    const push = (wanted) => {
      // One dialog can open another one, which then lies above it.
      const place = [...document.querySelectorAll("dialog")].at(-1) ?? document;
      const all = [...place.querySelectorAll("button, a, summary")];
      const found = all.find((one) => one.innerText.trim() === wanted && !one.disabled);
      found?.click();
      return Boolean(found);
    };
    return eventually(`a button "${name}"`, () => this.run(push, name), patience);
  }

  /** Closes a dialog. The page goes on by itself then, and would undo what comes too early. */
  async finish(name = "Done") {
    await this.press(name);
    const gone = (name) =>
      [...document.querySelectorAll("dialog button")].every((one) => one.innerText.trim() !== name);
    await eventually("the end of the dialog", () => this.run(gone, name));
  }

  /** Presses the button with this name in the line of a table with this text. */
  pressBeside(text, name) {
    const push = (text, wanted) => {
      const line = [...document.querySelectorAll("tr")].find((one) => one.innerText.includes(text));
      const all = [...(line?.querySelectorAll("button") ?? [])];
      const found = all.find((one) => one.innerText.trim() === wanted && !one.disabled);
      found?.click();
      return Boolean(found);
    };
    return eventually(`a button "${name}" beside "${text}"`, () => this.run(push, text, name));
  }

  /** Fills in the field with this name. */
  fill(name, value) {
    const write = (wanted, text) => {
      const labels = [...document.querySelectorAll("label")];
      const label = labels.find((one) => one.firstElementChild?.innerText.trim() === wanted);
      const input = label?.querySelector("input, select, textarea");
      if (!input) return false;
      // A choice can be named by its words.
      const option = [...(input.options ?? [])].find((one) => one.innerText.trim() === text);
      const value = option ? option.value : text;
      input.value = value;
      input.dispatchEvent(new Event("change", { bubbles: true }));
      return input.value === value;
    };
    return eventually(`a field "${name}"`, () => this.run(write, name, value));
  }

  /** Ticks the box whose name begins like this. */
  tick(name) {
    const push = (wanted) => {
      const labels = [...document.querySelectorAll("label.check")];
      const label = labels.find((one) => one.innerText.trim().startsWith(wanted));
      const box = label?.querySelector("input");
      if (box && !box.checked) box.click();
      return Boolean(box?.checked);
    };
    return eventually(`a box "${name}"`, () => this.run(push, name));
  }

  /** Clicks into the middle of something. */
  async click(selector) {
    const middle = (selector) => {
      const one = document.querySelector(selector);
      one?.scrollIntoView({ block: "center" });
      const { left, top, width, height } = one.getBoundingClientRect();
      return { x: left + width / 2, y: top + height / 2 };
    };
    const place = await this.run(middle, selector);
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
      await this.call("Input.dispatchMouseEvent", { type, ...place, button: "left", clickCount: 1 });
    }
  }

  /** Presses a key like a person does. With `modifiers`, 1 is Alt and 2 is Ctrl. */
  async key(key, code = "", modifiers = 0) {
    const text = [...key].length === 1 ? { text: key } : {};
    await this.call("Input.dispatchKeyEvent", { type: "keyDown", key, code, modifiers, ...text });
    await this.call("Input.dispatchKeyEvent", { type: "keyUp", key, code, modifiers });
  }

  /** Chooses a file for the field with this name. */
  async attach(name, file) {
    const find = (wanted) => {
      const labels = [...document.querySelectorAll("label")];
      const label = labels.find((one) => one.firstElementChild?.innerText.trim() === wanted);
      return label?.querySelector("input[type=file]");
    };
    const { result } = await this.call("Runtime.evaluate", {
      expression: `(${find})(${JSON.stringify(name)})`,
    });
    if (!result.objectId) throw new Error(`there is no field "${name}" for a file`);
    await this.call("DOM.setFileInputFiles", { files: [file], objectId: result.objectId });
  }

  async picture(file) {
    const { data } = await this.call("Page.captureScreenshot", { captureBeyondViewport: true });
    await writeFile(file, Buffer.from(data, "base64"));
  }

  stop() {
    this.#socket.close();
    this.#child.kill();
  }
}
