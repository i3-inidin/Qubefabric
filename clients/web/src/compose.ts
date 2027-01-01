// What a Compose file says about its programs, as if each had a "docker run" line.

import type { Check, Given } from "./additions.js";
import { cubeName, isOutside, type Line, mebibytes, split, target } from "./line.js";
import type { Value } from "./yaml.js";

type Map = { [name: string]: Value };
/** Files that the person has added, by their names without folders. */
export type Brought = Record<string, Pick<Given, "content" | "base64">>;

/** The value as a map. Everything else counts as an empty one. */
export function map(value: Value | undefined): Map {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

export function list(value: Value | undefined): Value[] {
  return Array.isArray(value) ? value : value === null || value === undefined ? [] : [value];
}

/** A word. Maps and lists have none. */
export function word(value: Value | undefined): string {
  return value === null || value === undefined || typeof value === "object" ? "" : String(value);
}

/** Words of a command, which may be one text. */
function words(value: Value | undefined): string[] {
  return Array.isArray(value) ? value.map(word) : split(word(value));
}

/** An empty line for a program. */
export function empty(name: string, image: string): Line {
  return { image, name: cubeName(name), environment: {}, folders: [], words: [], notes: [] };
}

/** Seconds for `1m30s` or `90`. */
function seconds(value: Value | undefined): number | undefined {
  const text = word(value);
  if (/^\d+$/.test(text)) return Number(text);
  const parts = [...text.matchAll(/(\d+(?:\.\d+)?)(ms|h|m|s)/g)];
  if (!parts.length) return undefined;
  const factor: Record<string, number> = { h: 3600, m: 60, s: 1, ms: 0.001 };
  const sum = parts.reduce((all, [, number, unit = ""]) => all + Number(number) * (factor[unit] ?? 0), 0);
  return Math.max(1, Math.round(sum));
}

/** Replaces `${NAME:-usual}` by what the .env file says, or by the usual value. */
function settle(value: Value, known: Record<string, string>, missing: Set<string>): Value {
  if (Array.isArray(value)) return value.map((one) => settle(one, known, missing));
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([name, one]) => [name, settle(one, known, missing)]));
  }
  if (typeof value !== "string") return value;
  return value.replace(
    /\$(?:\$|\{(\w+)(?::?([-?+])([^}]*))?\}|([A-Za-z_]\w*))/g,
    (all, name?: string, kind?: string, usual?: string, short?: string) => {
      if (all === "$$") return "$";
      const found = known[name ?? short ?? ""];
      if (found) return kind === "+" ? (usual ?? "") : found;
      if (kind === "-") return usual ?? "";
      if (kind !== "+") missing.add(name ?? short ?? "");
      return "";
    },
  );
}

function check(value: Value | undefined): Check | undefined {
  const { test, interval, timeout, retries, start_period: start, disable } = map(value);
  const [kind = "", ...rest] = list(test).map(word);
  if (word(disable) === "true" || !kind || kind === "NONE") return undefined;
  const command =
    kind === "CMD" ? rest : ["/bin/sh", "-c", kind === "CMD-SHELL" ? rest.join(" ") : kind];
  return {
    command,
    everySeconds: seconds(interval) ?? 30,
    timeoutSeconds: seconds(timeout) ?? 30,
    failures: Number(word(retries)) || 3,
    startSeconds: seconds(start) ?? 60,
  };
}

/** Variables, as a map or as a list with `NAME=value`. */
function variables(value: Value | undefined, line: Line): void {
  const all = Array.isArray(value)
    ? value.map((one): [string, string | undefined] => {
        const [name = "", ...rest] = word(one).split("=");
        return [name, rest.length ? rest.join("=") : undefined];
      })
    : Object.entries(map(value)).map(([name, one]): [string, string | undefined] => [
        name,
        one === null ? undefined : word(one),
      ]);
  for (const [name, one] of all) {
    if (one === undefined) line.notes.push(`The file names no value for the variable ${name}.`);
    else line.environment[name] = one;
  }
}

/** The name of a file without its folders. */
function last(path: string): string {
  return path.split(/[\\/]/).pop() ?? "";
}

/** Gives the Cube a file that the person has added, or says that it is missing. */
function bring(source: string, path: string, line: Line, files: Brought): void {
  const found = files[last(source)];
  if (found) line.files = [...(line.files ?? []), { path, ...found }];
  else line.notes.push(`It needs the file ${last(source)} at ${path}. Add it above, or later under Files.`);
}

function volumes(value: Value | undefined, line: Line, files: Brought): void {
  const brought: string[] = [];
  for (const one of list(value)) {
    const long = map(one);
    const short = word(one);
    const path = short ? target(short) : word(long.target).replace(/(.)\/+$/, "$1");
    if (!path.startsWith("/")) continue;
    if (word(long.type) === "tmpfs") {
      line.temporary = [...(line.temporary ?? []), path];
      continue;
    }
    const outside = short ? short.includes(":") && isOutside(short) : word(long.type) === "bind";
    const source = short ? short.slice(0, short.indexOf(`:${path}`)) : word(long.source);
    if (/docker\.sock$/.test(source)) {
      line.notes.push("It wants to control Docker. That is not possible here.");
      continue;
    }
    if (outside && /[^.]\.(?!d$)[\w-]+$/.test(last(source))) {
      bring(source, path, line, files);
      continue;
    }
    line.folders.push(path);
    if (outside) brought.push(path);
  }
  if (brought.length) {
    line.notes.push(
      `It brings folders of its own to ${brought.join(", ")}. The Cube begins without what is in them.`,
    );
  }
}

/** Files and secrets that the file describes at its end. */
function described(service: Map, root: Map, line: Line, brought: Brought): void {
  for (const one of list(service.configs)) {
    const name = word(one) || word(map(one).source);
    const path = word(map(one).target) || `/${name}`;
    const { content, file } = map(map(root.configs)[name]);
    if (content === undefined) bring(word(file) || name, path, line, brought);
    else line.files = [...(line.files ?? []), { path, content: word(content) }];
  }
  const secrets = list(service.secrets).map((one) => word(one) || word(map(one).source));
  if (!secrets.length) return;
  line.secrets = secrets.map((name) => ({ name: cubeName(name) }));
  for (const name of secrets) {
    const own = cubeName(name);
    const other = own === name ? "" : ` It is the file /run/secrets/${own} then, not ${name}.`;
    line.notes.push(`Store the secret ${own} first, on the page with its settings.${other}`);
  }
}

const KNOWN = new Set(
  ("image name container_name command entrypoint environment env_file volumes tmpfs ports expose user " +
    "mem_limit cpus pids_limit deploy healthcheck depends_on restart stop_grace_period configs secrets " +
    "networks hostname labels logging tty stdin_open init build read_only platform pull_policy " +
    "security_opt cap_drop profiles").split(" "),
);

function service(name: string, own: Map, root: Map, files: Brought): Line {
  const line = empty(name, word(own.image));
  if (!line.image) {
    line.notes.push("It is built from sources and names no image. Build and publish its image first.");
    return line;
  }
  for (const one of list(own.env_file)) {
    const source = last(word(one) || word(map(one).path));
    const found = files[source];
    if (!found) line.notes.push(`Its variables are in the file ${source}. Add it above, or later under Variables.`);
    const lines = (found?.content ?? "").split(/\r?\n/).filter((text) => /^\s*\w+=/.test(text));
    variables(lines.map((text) => text.trim().replace(/=(["'])(.*)\1$/, "=$2")), line);
  }
  variables(own.environment, line);
  volumes(own.volumes, line, files);
  const temporary = list(own.tmpfs).map((one) => word(one).split(":")[0] ?? "");
  if (temporary.length) line.temporary = [...(line.temporary ?? []), ...temporary];
  const ports = list(own.ports).map(
    (one) => word(one) || `${word(map(one).published)}:${word(map(one).target)}`,
  );
  if (ports.length) {
    line.notes.push(`Opening ports (${ports.join(", ")}) is a step of its own, on the page Ingress.`);
  }
  const [entrypoint, ...rest] = words(own.entrypoint);
  if (entrypoint) line.entrypoint = entrypoint;
  line.words = [...rest, ...words(own.command)];
  if (word(own.user)) line.user = word(own.user);
  const limits = map(map(map(own.deploy).resources).limits);
  const memory = mebibytes(word(own.mem_limit) || word(limits.memory));
  if (memory) line.memoryMib = memory;
  const cores = Number(word(own.cpus) || word(limits.cpus));
  if (cores > 0) line.cpuPercent = Math.max(1, Math.round(cores * 100));
  const processes = Number(word(own.pids_limit) || word(limits.pids));
  if (processes > 0) line.processes = processes;
  const health = check(own.healthcheck);
  if (health) line.health = health;
  const stop = seconds(own.stop_grace_period);
  if (stop) line.stopTimeoutSeconds = stop;
  const restart = word(own.restart);
  if (/^(no|false)$/.test(restart)) line.restart = false;
  const needs = Array.isArray(own.depends_on) ? own.depends_on.map(word) : Object.keys(map(own.depends_on));
  if (needs.length) line.needs = needs.map(cubeName);
  described(own, root, line, files);
  const left = Object.keys(own).filter((one) => !KNOWN.has(one) && !one.startsWith("x-"));
  if (left.length) line.notes.push(`This has no counterpart here: ${left.join(", ")}.`);
  return line;
}

/** All programs of a Compose file. */
export function fromCompose(file: Value, files: Brought): Line[] {
  const missing = new Set<string>();
  const usual = Object.fromEntries(
    (files[".env"]?.content ?? "").split(/\r?\n/).flatMap((text) => {
      const [, name, value] = text.match(/^\s*(\w+)=(.*?)\s*$/) ?? [];
      return name ? [[name, (value ?? "").replace(/^(["'])(.*)\1$/, "$2")]] : [];
    }),
  );
  const root = map(settle(file, usual, missing));
  const all = Object.entries(map(root.services)).map(([name, own]) => service(name, map(own), root, files));
  if (missing.size) {
    const names = [...missing].join(", ");
    for (const line of all) line.notes.push(`The file expects values for ${names}, which are empty now. Add its .env file above.`);
  }
  return all;
}
