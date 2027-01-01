// One Cube: what it does, what it says, and what can be done with it.

import { careOf } from "./care.js";
import { course } from "./chart.js";
import { commands } from "./commands.js";
import { scopeOf } from "./exports.js";
import { short, size } from "./format.js";
import { cutOff, incident } from "./incident.js";
import { type Entry, row } from "./menus.js";
import { give } from "./orders.js";
import { detail, kind, state } from "./overview.js";
import { badge, button, element, facts, field, notice, section, table, tell } from "./page.js";
import { type Cube, type Overview, text } from "./server.js";

/** Lines of output on the page. */
const LINES = 500;
/** New output is read after so many milliseconds. */
const PAUSE = 2000;

function digest(name: string | null | undefined): HTMLElement | null {
  return name ? element("code", { title: name }, short(name)) : null;
}

/** Buttons for everything that can be done with it. */
export function actions(cube: Cube, stock: string, refresh: () => void): HTMLElement {
  const order = (order: string, title: string) => () =>
    give({ order, cube: cube.name }, title).then(refresh);
  const over = (cube.state === "ended" || cube.state === "new") && !cube.wanted;
  // With the settings and the image of its latest run.
  const again = (order: string, title: string) => async () => {
    const manifest = await text({ ask: "manifest", cube: cube.name });
    await give({ order, cube: cube.name, manifest, images: stock }, title);
    refresh();
  };
  const remove = async () => {
    if (await give({ order: "removeCube", cube: cube.name }, `Delete ${cube.name}`)) {
      location.hash = "";
    } else refresh();
  };
  // Its next time has not come, but somebody does not want to wait.
  const early = cube.state === "planned"
    ? button("Run it now", again("startCube", `Run ${cube.name} now`))
    : null;
  const change = element("a", { href: `#change/${cube.name}`, class: "button plain" }, "Change");
  if (over) {
    const start = again("startCube", `Start ${cube.name}`);
    return element(
      "div",
      { class: "buttons" },
      cube.state === "new" ? null : button("Start", start),
      change,
      button("Delete", remove, "danger"),
    );
  }
  return element(
    "div",
    { class: "buttons" },
    cube.machine && cube.state === "running"
      ? element("a", { href: `#screen/${cube.name}`, class: "button" }, "Screen and keyboard")
      : null,
    cube.former
      ? button("Return to the former version", order("revertCube", `Return ${cube.name}`), "plain")
      : null,
    change,
    early ?? button("Restart", again("updateCube", `Restart ${cube.name}`), "plain"),
    button("Stop", order("stopCube", `Stop ${cube.name}`)),
    button("End by force", order("forceEnd", `End ${cube.name} by force`), "danger"),
  );
}

/** The output on the page. It stays while the rest of the page is renewed. */
let present: { cube: string; whole: HTMLElement; restore: () => void } | undefined;

/** The output. It goes on by itself, unless somebody reads further up. */
export function output(cube: Cube, title = "Output"): HTMLElement {
  if (present?.cube === cube.name) {
    requestAnimationFrame(present.restore);
    return present.whole;
  }
  const words = element("pre", { class: "output", tabindex: 0 }, "Reading …");
  const find = field("Search", { type: "search", placeholder: "for example error" });
  let place = 0;
  let atEnd = true;
  let latest = 0;
  const restore = () => {
    words.scrollTop = atEnd ? words.scrollHeight : place;
  };
  words.addEventListener("scroll", () => {
    place = words.scrollTop;
    atEnd = place + words.clientHeight >= words.scrollHeight - 30;
  });
  const load = async () => {
    latest += 1;
    const mine = latest;
    const wanted = find.input.value.trim();
    const said = await text({ ask: "output", cube: cube.name, last: LINES, find: wanted });
    const nothing = wanted
      ? "Nothing of what is kept contains this."
      : "It has not written anything yet.";
    const next = said || nothing;
    const reading = !atEnd || !getSelection()?.isCollapsed;
    if (mine !== latest || reading || next === words.textContent) return;
    words.textContent = next;
    restore();
  };
  find.input.addEventListener("change", () => {
    find.input.defaultValue = find.input.value;
    // After another search, the place somebody was reading means nothing.
    atEnd = true;
    load().catch(tell);
  });
  const whole = section(
    title,
    element("div", { class: "fields" }, find.whole),
    words,
    element(
      "p",
      { class: "hint" },
      `The latest ${LINES} lines. New ones appear by themselves while you are at the end.`,
    ),
  );
  const mine = { cube: cube.name, whole, restore };
  present = mine;
  // The first lines may be there before the page is.
  requestAnimationFrame(restore);
  const follow = async () => {
    do {
      if (!document.hidden) await load();
      await new Promise((done) => setTimeout(done, PAUSE));
    } while (whole.isConnected && present === mine);
  };
  follow()
    .catch(tell)
    .finally(() => {
      if (present === mine) present = undefined;
    });
  return whole;
}

function healthy({ health }: Cube): string | null {
  if (!health) return null;
  const word = { starting: "getting ready", healthy: "healthy", unhealthy: "unhealthy" }[health.condition];
  return health.detail ? `${word}: ${health.detail}` : word;
}

/** To whom it belongs, if it is an extension, and who belongs to it. */
function family(cube: Cube, all: Cube[]): HTMLElement | null {
  const link = (name: string) => element("a", { href: `#cube/${name}` }, name);
  const own = all.filter((other) => other.extends?.cube === cube.name);
  const rows = [
    ...(cube.extends?.volumes ?? []).map(({ name, path, writable }) => [
      "belongs to",
      link(cube.extends?.cube ?? ""),
      `its volume ${name} is at ${path}, ${writable ? "can be changed" : "read only"}`,
    ]),
    ...own.map((other) => ["has the extension", link(other.name), other.state]),
  ];
  return rows.length > 0 ? section("Extension", table(["", "Cube", ""], rows, "")) : null;
}

function again(cube: Cube): string {
  if (cube.planned) return "starts by itself at its times";
  return cube.wanted ? "starts by itself after its end and after a restart" : "never by itself";
}

/** Its type, and for a virtual machine what it consists of. */
function composition(cube: Cube): string {
  if (!cube.machine) return kind(cube);
  const { processors, memoryMib, diskGib } = cube.machine;
  return `${kind(cube)}, processors: ${processors}, memory: ${size(memoryMib)}, disk: ${diskGib} GiB`;
}

/** How much it uses. */
export function usage(cube: Cube): HTMLElement {
  return section("Usage", course(cube.name, cube.memoryLimitMib));
}

/** How it is doing. */
export function condition(cube: Cube): HTMLElement {
  const manifest = element("pre", { class: "output", tabindex: 0 }, "Reading …");
  const settings = element("details", {}, element("summary", {}, "Show its manifest"), manifest);
  settings.addEventListener("toggle", () => {
    if (!settings.open) return;
    text({ ask: "manifest", cube: cube.name })
      .then((words) => {
        manifest.textContent = words;
      })
      .catch(tell);
  });
  return section(
    "State",
    facts([
      ["Type", composition(cube)],
      ["Now", detail(cube) || cube.state],
      ["Health", healthy(cube)],
      ["Times", cube.planned?.times ?? null],
      ["Next run", cube.planned?.next ?? null],
      ["Run", cube.instance ?? null],
      ["Image", digest(cube.image)],
      ["Label", cube.label ?? null],
      ["Signed by", digest(cube.signer)],
      ["Identity", digest(cube.identity)],
      ["Again", again(cube)],
    ]),
    cube.state === "new" ? null : settings,
  );
}

/** With whom it may talk. */
function neighbours({ name }: Cube, { server }: Overview): HTMLElement {
  const links = server.connections
    .filter((rule) => rule.from === name || rule.to === name)
    .map((rule) =>
      rule.from === name
        ? ["may reach", rule.to, String(rule.port)]
        : ["reachable for", rule.from, String(rule.port)],
    );
  return section(
    "Connections",
    table(["", "Cube", "Port"], links, "No connection is allowed."),
    element("a", { href: "#connections" }, "Change connections"),
  );
}

function kept({ name }: Cube, { server }: Overview): HTMLElement {
  const own = server.volumes
    .filter((volume) => volume.cube === name)
    .map((volume) => [
      volume.name,
      volume.filledMib === null
        ? size(volume.sizeMib)
        : `${size(volume.filledMib)} of ${size(volume.sizeMib)}`,
      volume.inUse ? "in use" : "closed",
    ]);
  return section("Volumes", table(["Name", "Size", ""], own, "It keeps no data."));
}

/** Its pages. Before the first start, most of them would be empty. */
function menu(cube: Cube): Entry[] {
  const first: Entry[] = [["", "State"], ["connections", "Connections"], ["storage", "Storage"]];
  if (cube.state === "new") return first;
  return [
    ["", "State"],
    ["usage", "Usage"],
    ["output", "Output"],
    ["commands", "Commands"],
    ["connections", "Connections"],
    ["storage", "Storage"],
    ...(cube.care ? [["versions", "Versions"] as Entry] : []),
    ["incident", "Cut off"],
  ];
}

/** One of its pages. */
export function cubePage(
  name: string,
  wanted: string,
  overview: Overview,
  refresh: () => void,
): Node[] {
  const { cubes, stock } = overview.server;
  const cube = cubes.find((one) => one.name === name);
  if (!cube) return [notice("warn", `There is no Cube ${name}.`)];
  const entries = menu(cube);
  const sub = entries.some(([place]) => place === wanted) ? wanted : "";
  const parts: Record<string, () => (HTMLElement | string | null)[]> = {
    "": () => [condition(cube), family(cube, cubes)],
    usage: () => [usage(cube)],
    output: () => [output(cube)],
    commands: () => [commands(cube, refresh)],
    connections: () => [neighbours(cube, overview)],
    storage: () => [kept(cube, overview), cube.state === "new" ? null : scopeOf(cube, refresh)],
    versions: () => [careOf(cube, overview, refresh)],
    incident: () => [incident(cube, refresh)],
  };
  return [
    element("div", { class: "title" }, element("h1", {}, name), badge(kind(cube), ""), state(cube)),
    cube.waiting ? notice("warn", element("pre", {}, cube.waiting)) : null,
    cube.supervised === false
      ? notice("warn", "Nobody watches this Cube. Please stop it and start it again.")
      : null,
    cutOff(cube, refresh),
    actions(cube, stock, refresh),
    row(`cube/${name}`, sub, entries),
    ...(parts[sub]?.() ?? []),
  ].filter((part): part is HTMLElement => part instanceof HTMLElement);
}
