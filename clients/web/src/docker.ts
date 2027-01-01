// From the name of a Docker image, or a complete "docker run" line, to a running
// Cube: everything that the image says about itself is filled in.

import { load } from "./additions.js";
import { type Brought, fromCompose, map } from "./compose.js";
import { formPage } from "./create.js";
import { short } from "./format.js";
import { fromKubernetes } from "./kubernetes.js";
import { type Line, read } from "./line.js";
import type { Manifest } from "./manifest.js";
import { give } from "./orders.js";
import { area, button, element, facts, field, notice, section, table } from "./page.js";
import { random } from "./secrets.js";
import { data, type FetchedImage, type Overview } from "./server.js";
import { matching, ownSection, steps, type Template, templatesSection, whole } from "./templates.js";
import { documents } from "./yaml.js";

/** What the server makes of an image. */
interface Suggestion {
  name: string;
  folder: string;
  manifest: Manifest;
  command: string[];
  /** The words of the command that stay if somebody gives other arguments. */
  entrypoint: string[];
  ports: string[];
  /** Folders in which it wants to keep something. */
  data: string[];
  password: { secret: string; variable: string; missing: boolean } | null;
  notes: string[];
}

/** Until the page is loaded anew. Such a line can contain passwords. */
let line: Line | undefined;
/** The programs of the file that was read last. */
let several: Line[] = [];
/** Made up once, so that the page can renew itself. */
const passwords = new Map<string, string>();

/** The way to the image, which is the same as for a template. */
function way(image: string): Template {
  return {
    key: "docker",
    title: image,
    about: "",
    image,
    exact: true,
    name: "",
    manifest: () => ({}) as Manifest,
    notes: () => [],
  };
}

function overlap(one: string, other: string): boolean {
  return `${one}/`.startsWith(`${other}/`) || `${other}/`.startsWith(`${one}/`);
}

/** Adds what somebody has written in the line. */
function merge(suggestion: Suggestion, wish: Line, { server }: Overview): Suggestion {
  const { manifest, password, notes } = suggestion;
  const environment = { ...manifest.environment };
  for (const [name, value] of Object.entries(wish.environment)) {
    // It is stored as a secret instead.
    if (password && name === password.variable) passwords.set(password.secret, value);
    else environment[name] = value;
  }
  const own = password && wish.environment[password.variable] !== undefined;
  if (own && !password.missing) {
    notes.push(`The secret ${password.secret} is there already. It counts, not the password in the line.`);
  }
  const open = Object.keys(environment).filter((one) => /(PASSWORD|SECRET|TOKEN)$/.test(one));
  if (open.length) {
    notes.push(
      `Whoever may look at this server can read variables. For ${open.join(", ")}, better store a secret.`,
    );
  }
  const volumes = [...(manifest.volumes ?? [])];
  const writable = [...(manifest.writable ?? [])];
  const further = wish.folders.filter(
    (path) => ![...volumes, ...writable].some((one) => overlap(one.path, path)),
  );
  for (const path of (wish.temporary ?? []).filter((one) => !further.includes(one))) {
    if (![...volumes, ...writable].some((one) => overlap(one.path, path))) {
      writable.push({ path, sizeMib: 64 });
    }
  }
  for (const path of further) {
    if (server.kms) {
      const name = volumes.length ? `data-${volumes.length + 1}` : "data";
      volumes.push({ name, path, sizeMib: 2048 });
    } else {
      writable.push({ path, sizeMib: 64 });
    }
  }
  const command = wish.entrypoint
    ? [wish.entrypoint, ...wish.words]
    : wish.words.length
      ? [...suggestion.entrypoint, ...wish.words]
      : undefined;
  const memoryMib = wish.memoryMib ?? manifest.memoryMib;
  const health = wish.health ?? manifest.health;
  const fits = <T extends { sizeMib: number }>(one: T): T => ({
    ...one,
    sizeMib: Math.min(one.sizeMib, memoryMib),
  });
  return {
    ...suggestion,
    notes: [...notes, ...wish.notes],
    data: [...suggestion.data, ...further],
    manifest: {
      ...manifest,
      environment,
      volumes,
      writable: writable.map(fits),
      memoryMib,
      ...(command ? { command } : {}),
      ...(wish.user ? { user: wish.user } : {}),
      ...(wish.cpuPercent ? { cpuPercent: wish.cpuPercent } : {}),
      ...(wish.processes ? { processes: wish.processes } : {}),
      ...(wish.stopTimeoutSeconds ? { stopTimeoutSeconds: wish.stopTimeoutSeconds } : {}),
      ...(wish.restart === undefined ? {} : { restart: wish.restart }),
      ...(wish.secrets ? { secrets: [...(manifest.secrets ?? []), ...wish.secrets] } : {}),
      ...(wish.needs ? { needs: wish.needs } : {}),
      ...(wish.files ? { files: wish.files } : {}),
      ...(health ? { health } : {}),
      ...(wish.schedule ? { schedule: wish.schedule, restart: false } : {}),
    },
  };
}

/** Asks the server what it suggests for this image. */
async function suggest(image: FetchedImage, overview: Overview): Promise<Suggestion> {
  const wish = line && whole(line.image) === image.name ? line : undefined;
  const ask = (name: string) => data<Suggestion>({ ask: "suggest", image: image.image, name });
  const taken = (name: string) => overview.server.cubes.some((cube) => cube.name === name);
  const first = await ask(wish?.name ?? "");
  let name = first.name;
  for (let number = 2; taken(name); number += 1) name = `${first.name}-${number}`;
  const suggestion = name === first.name ? first : await ask(name);
  return wish ? merge(suggestion, wish, overview) : suggestion;
}

/** What will be started, for people. */
function shown({ name, manifest, command, ports, data: kept, password }: Suggestion): HTMLElement {
  const temporary = (manifest.writable ?? []).map((one) => one.path);
  const variables = Object.entries(manifest.environment ?? {});
  return facts([
    ["Name", name],
    ["Program", element("code", {}, (manifest.command ?? command).join(" "))],
    ["Runs as", manifest.user ?? "the user of the image"],
    ["Listens on", ports.join(", ") || "nothing that the image names"],
    ["Keeps data in", kept.join(", ")],
    ["Empty at each start", temporary.filter((path) => !kept.includes(path)).join(", ")],
    ["Password", password && `the secret ${password.secret}`],
    ["Variables", variables.map(([name, value]) => `${name}=${value}`).join("\n")],
    ["Files", (manifest.files ?? []).map((one) => one.path).join(", ")],
    ["Secrets", (manifest.secrets ?? []).map((one) => one.name).join(", ")],
    ["Needs", (manifest.needs ?? []).join(", ")],
    ["Health check", manifest.health && "yes"],
    ["Times", manifest.schedule && "it runs at certain times only"],
    ["Limits", `${manifest.memoryMib} MiB memory, ${manifest.cpuPercent} percent of a core`],
  ]);
}

/** The third step: everything is there, one button starts it. */
function ready(suggestion: Suggestion, done: (cube: string) => void): HTMLElement {
  const { name, manifest, folder, password, notes } = suggestion;
  let secret: ReturnType<typeof field> | undefined;
  if (password?.missing) {
    const made = passwords.get(password.secret) ?? random();
    passwords.set(password.secret, made);
    secret = field(
      "Its password",
      { value: made, required: true },
      `Note it down, it is never shown again. It is stored as the secret ${password.secret}`,
    );
  }
  const start = async () => {
    if (secret && password) {
      if (!secret.input.reportValidity()) return;
      const order = { order: "setSecret", name: password.secret, value: secret.input.value };
      if (!(await give(order, `Store ${password.secret}`))) return;
      // From now on it is there, even if the start fails.
      password.missing = false;
      passwords.delete(password.secret);
      secret.whole.remove();
      secret = undefined;
    }
    const words = JSON.stringify(manifest, null, 2);
    const order = { order: "startCube", cube: name, manifest: words, images: folder };
    if (await give(order, `Start ${name}`)) {
      line = undefined;
      done(name);
    }
  };
  return element(
    "div",
    {},
    shown(suggestion),
    ...notes.map((words) => notice(words.includes("LOST") ? "warn" : "", words)),
    secret ? element("div", { class: "fields" }, secret.whole) : null,
    element(
      "div",
      { class: "buttons left" },
      button("Start it", start),
      element("a", { href: `#adapt/${encodeURIComponent(manifest.image)}`, class: "button plain" }, "Change something first"),
    ),
    element(
      "p",
      { class: "quiet" },
      "Afterwards, publish its pages on the page Ingress, or let other Cubes reach it on the page Connections.",
    ),
  );
}

/** Fetches the image if it is not there yet, and goes on to its page. */
async function setUp(wish: Line, overview: Overview): Promise<void> {
  const image = whole(wish.image);
  line = wish;
  if (!matching(way(image), overview)) {
    const order = { order: "fetchImage", name: image, account: "", secret: "", offline: false };
    if (!(await give(order, "Fetch an image"))) return;
  }
  location.hash = `docker/${encodeURIComponent(image)}`;
}

/** Cubes that others need come first. */
function sorted(lines: Line[]): Line[] {
  const all: Line[] = [];
  const add = (one: Line, above: Line[]) => {
    if (all.includes(one) || above.includes(one)) return;
    for (const name of one.needs ?? []) {
      const other = lines.find((other) => other.name === name);
      if (other) add(other, [...above, one]);
    }
    all.push(one);
  };
  for (const one of lines) add(one, []);
  return all;
}

/** The programs of the file, one after another. */
function programs(overview: Overview): HTMLElement | null {
  if (!several.length) return null;
  const rows = several.map((one) => {
    const there = overview.server.cubes.some(({ name, state }) => name === one.name && state !== "new");
    return [
      one.name,
      one.image || "no image",
      (one.needs ?? []).join(", "),
      there
        ? element("a", { href: `#cube/${one.name}` }, "is there")
        : one.image
          ? button(`Set up ${one.name}`, () => setUp(one, overview))
          : element("span", { class: "hint" }, one.notes.join(" ")),
    ];
  });
  const forget = () => {
    several = [];
    document.querySelector("#programs")?.remove();
  };
  const whole = section(
    "From your file",
    element(
      "p",
      { class: "quiet" },
      "Each program becomes a Cube. Begin at the top. Which of them may reach each other is set on the page Connections.",
    ),
    table(["Cube", "Image", "Needs", ""], rows, ""),
    button("Forget this file", forget, "plain"),
  );
  whole.id = "programs";
  return whole;
}

/** A Compose or Kubernetes file. */
function fromFile(overview: Overview): HTMLElement {
  const words = area("Content of the file", 10, "services:\n  web:\n    image: nginx");
  words.input.required = false;
  const own = field(
    "Or choose files",
    { type: "file", multiple: true },
    "Together with .env and further files that it names, if there are any",
  );
  const form = element("form", { class: "fields" }, words.whole, own.whole);
  form.addEventListener("submit", (event) => event.preventDefault());
  const take = async () => {
    const files: Brought = {};
    let text = words.input.value;
    for (const file of own.input.files ?? []) {
      const content = await load(file);
      const described = /^\s*(services|kind)\s*:/m.test(content.content) && /\.(ya?ml|json)$/i.test(file.name);
      // Kubernetes files often come in several parts.
      if (described && !content.base64) text += `\n---\n${content.content}`;
      else files[file.name] = content;
    }
    const all = documents(text);
    const compose = all.filter((one) => map(one).services);
    const found = compose.length
      ? compose.flatMap((one) => fromCompose(one, files))
      : fromKubernetes(all);
    if (!found.length) throw new Error("This file describes no program. It needs services, or for example a Deployment.");
    several = sorted(found);
    document.querySelector("#programs")?.remove();
    const list = programs(overview);
    if (list) whole.after(list);
    list?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  };
  form.append(element("div", { class: "all" }, button("Read it", take)));
  const whole = section(
    "Compose or Kubernetes file",
    element(
      "p",
      { class: "quiet" },
      "Each program in it becomes a Cube of its own. Nothing starts before you have looked at it.",
    ),
    form,
  );
  return whole;
}

/** The field for one image. */
function fromLine(overview: Overview): HTMLElement {
  const input = field(
    "Image or docker run line",
    { placeholder: "redis:8, or docker run -e POSTGRES_PASSWORD=… postgres:18", required: true },
    "As on Docker Hub. Without a version, the latest one is meant",
  );
  input.whole.classList.add("all");
  const begin = async () => {
    if (!input.input.reportValidity()) return;
    await setUp(read(input.input.value), overview);
  };
  const form = element("form", { class: "fields" }, input.whole);
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(element("div", { class: "all" }, button("Fetch and set up", begin)));
  return section(
    "From Docker",
    element(
      "p",
      { class: "quiet" },
      "Qubefabric fetches the image, reads what it needs, and fills in user, folders, limits " +
        "and password. Then one button starts it.",
    ),
    form,
  );
}

/** One of the pages on which a new Cube begins. */
export function beginPage(sub: string, overview: Overview): Node[] {
  const title = element("h1", {}, "New Cube");
  if (sub === "docker") return [title, fromLine(overview)];
  if (sub === "image") return [title, ownSection()];
  if (sub !== "file") return [title, templatesSection(overview)];
  const list = programs(overview);
  return [title, fromFile(overview), ...(list ? [list] : [])];
}

/** The page for one image. */
export async function dockerPage(
  image: string,
  overview: Overview,
  done: (cube: string) => void,
  refresh: () => void,
): Promise<Node[]> {
  const name = whole(image);
  const found = matching(way(name), overview);
  const suggestion = found?.accepted ? await suggest(found, overview) : undefined;
  const last = {
    title: "Start it with these settings",
    content: () => (suggestion ? ready(suggestion, done) : element("span", {})),
  };
  return [
    element("h1", {}, "From Docker"),
    section(name.replace(/@sha256:(.{12}).*/, ", $1"), steps(way(name), overview, refresh, last)),
  ];
}

/** The same settings as a form, to change them before the start. */
export async function adaptPage(
  digest: string,
  overview: Overview,
  done: (cube: string) => void,
  refresh: () => void,
): Promise<Node[]> {
  const image = overview.server.images.find((one) => one.image === digest && one.accepted);
  if (!image) return [notice("warn", `The image ${short(digest)} is not accepted here.`)];
  const { name, manifest, notes, password } = await suggest(image, overview);
  const missing = password?.missing
    ? [`Store its password first, on the sheet Variables and files, with the name ${password.secret}.`]
    : [];
  const chosen: Template = {
    ...way(image.name),
    name,
    manifest: () => manifest,
    notes: () => [...missing, ...notes],
  };
  return formPage({ template: chosen, image: digest }, overview, done, refresh);
}
