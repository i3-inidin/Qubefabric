// Reads a "docker run" line, as many programs name one in their instructions.

import type { Check, Given, Schedule } from "./additions.js";

/** What such a line says. */
export interface Line {
  image: string;
  name?: string;
  environment: Record<string, string>;
  /** Folders in the Cube that it wants to keep. */
  folders: string[];
  user?: string;
  memoryMib?: number;
  entrypoint?: string;
  /** Words after the image. */
  words: string[];
  /** What a person should know about the rest of the line. */
  notes: string[];
  // Only files for several programs say the following.
  cpuPercent?: number;
  processes?: number;
  stopTimeoutSeconds?: number;
  restart?: boolean;
  /** Folders that are empty at every start. */
  temporary?: string[];
  secrets?: { name: string; variable?: string }[];
  needs?: string[];
  files?: Given[];
  health?: Check;
  schedule?: Schedule;
}

/** Options without a value. All others have one. */
const ALONE = /^(-[ditPq]+|--(detach|interactive|tty|rm|init|privileged|publish-all|read-only|quiet|no-healthcheck|oom-kill-disable))$/;
/** Options that change nothing here. */
const WITHOUT_EFFECT =
  /^(-[ditq]+|--(detach|interactive|tty|rm|init|quiet|read-only|restart|pull|platform|hostname|log-driver|log-opt|label|stop-timeout|network-alias|no-healthcheck))$|^-[hl]$/;
const SHORT: Record<string, string> = {
  "-e": "--env",
  "-v": "--volume",
  "-p": "--publish",
  "-u": "--user",
  "-m": "--memory",
};

/** Takes a line apart like a shell. Nothing in it is carried out. */
export function split(text: string): string[] {
  const words: string[] = [];
  let word: string | undefined;
  let quote = "";
  const flat = text.replace(/\\\r?\n/g, " ");
  for (let at = 0; at < flat.length; at += 1) {
    const letter = flat[at] ?? "";
    if (letter === "\\" && quote !== "'" && at + 1 < flat.length) {
      at += 1;
      word = (word ?? "") + flat[at];
    } else if (quote) {
      if (letter === quote) quote = "";
      else word += letter;
    } else if (letter === "'" || letter === '"') {
      quote = letter;
      word ??= "";
    } else if (/\s/.test(letter)) {
      if (word !== undefined) words.push(word);
      word = undefined;
    } else {
      word = (word ?? "") + letter;
    }
  }
  if (quote) throw new Error("A quotation mark in this line is not closed.");
  if (word !== undefined) words.push(word);
  return words;
}

/** A name that a Cube can have. */
export function cubeName(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9]+/g, "-").slice(0, 64).replace(/^-+|-+$/g, "");
}

export function mebibytes(value: string): number | undefined {
  const [, number, unit = "b"] =
    value.toLowerCase().match(/^(\d+(?:\.\d+)?)([bkmg]?)(?:b|i|ib)?$/) ?? [];
  if (!number) return undefined;
  const factor = { b: 1 / 2 ** 20, k: 1 / 1024, m: 1, g: 1024 }[unit || "b"] ?? 1;
  return Math.max(16, Math.round(Number(number) * factor));
}

/** Whether the source of a volume is a folder or a file of the computer. */
export function isOutside(source: string): boolean {
  return /^([./~$]|[a-z]:)/i.test(source);
}

/** The folder in the Cube, from `source:target:options`. */
export function target(value: string): string {
  const parts = value.split(":");
  // A drive of Windows has a colon of its own.
  if (/^[a-z]$/i.test(parts[0] ?? "") && parts.length > 1) parts.splice(0, 2, "drive");
  return ((parts.length > 1 ? parts[1] : parts[0]) ?? "").replace(/(.)\/+$/, "$1");
}

/** From `type=volume,source=data,target=/data`. */
function mounted(value: string): string {
  const fields = value.split(",").map((part) => part.split("="));
  return fields.find(([name]) => /^(target|dst|destination)$/.test(name ?? ""))?.[1] ?? "";
}

/** Reads the name of an image, `docker pull` or `docker run` with its options. */
export function read(text: string): Line {
  const words = split(text.trim());
  while (/^(\$|sudo|docker|podman|container|run|pull|create)$/.test(words[0] ?? "")) words.shift();
  const line: Line = { image: "", environment: {}, folders: [], words: [], notes: [] };
  const left: string[] = [];
  const brought: string[] = [];
  const folder = (path: string, outside: boolean) => {
    if (!path.startsWith("/")) return;
    if (!line.folders.includes(path)) line.folders.push(path);
    if (outside) brought.push(path);
  };
  while (words[0]?.startsWith("-")) {
    const word = words.shift() ?? "";
    let option = word;
    let value = "";
    const equals = word.indexOf("=");
    if (word.startsWith("--") && equals > 0) {
      option = word.slice(0, equals);
      value = word.slice(equals + 1);
    } else if (!ALONE.test(word)) {
      // The value of a short option may follow without a space.
      const joined = !word.startsWith("--") && word.length > 2;
      option = joined ? word.slice(0, 2) : word;
      value = joined ? word.slice(2) : (words.shift() ?? "");
    }
    option = SHORT[option] ?? option;
    if (option === "--env") {
      const [name = "", ...rest] = value.split("=");
      if (rest.length) line.environment[name] = rest.join("=");
      else line.notes.push(`The line names no value for the variable ${name}.`);
    } else if (option === "--volume") {
      folder(target(value), isOutside(value) && value.includes(":"));
    } else if (option === "--mount") {
      folder(mounted(value), value.includes("type=bind"));
    } else if (option === "--tmpfs") {
      folder(value.split(":")[0] ?? "", false);
    } else if (option === "--publish") {
      const ports = value.split(":").slice(-2).join(":");
      line.notes.push(`Opening ports (${ports}) is a step of its own, on the page Ingress.`);
    } else if (option === "--name") {
      const name = cubeName(value);
      if (name) line.name = name;
    } else if (option === "--user") {
      line.user = value;
    } else if (option === "--memory") {
      const size = mebibytes(value);
      if (size) line.memoryMib = size;
    } else if (option === "--entrypoint") {
      line.entrypoint = value;
    } else if (!WITHOUT_EFFECT.test(option)) {
      left.push(option);
    }
  }
  line.image = words.shift() ?? "";
  if (!line.image) throw new Error("This line names no image. For example: docker run redis:8");
  line.words = words;
  if (brought.length) {
    line.notes.push(`The line brings files of its own to ${brought.join(", ")}. The Cube begins without them.`);
  }
  if (left.length) line.notes.push(`These options have no counterpart here: ${left.join(", ")}.`);
  return line;
}
