// Weaknesses and newer versions of images, strange behavior, and what happens then.

import { moment, short } from "./format.js";
import { give } from "./orders.js";
import { badge, button, element, extra, facts, field, notice, section, table, tell } from "./page.js";
import { type Cube, type Overview, type Weakness, text } from "./server.js";

const VERSIONS: [string, string][] = [
  ["show", "Show them here"],
  ["tell", "Show them, and send an alert"],
  ["install", "Install them by themselves"],
];
const SEVERITIES: [string, string][] = [
  ["critical", "9.0 or more, critical"],
  ["high", "7.0 or more, high"],
  ["medium", "4.0 or more, medium"],
  ["low", "Every weakness"],
];
const REACTIONS: [string, string][] = [
  ["off", "Nothing"],
  ["tell", "Send an alert"],
  ["limit", "Alert, and no new connections"],
  ["separate", "Alert, and no connections at all"],
  ["isolate", "Alert, and isolate the Cube"],
];

function choice(label: string, options: [string, string][], value: string, hint = "") {
  const input = element(
    "select",
    {},
    ...options.map(([value, words]) => element("option", { value }, words)),
  );
  input.value = value;
  const whole = element(
    "label",
    {},
    element("span", {}, label),
    input,
    hint ? element("span", { class: "hint" }, hint) : null,
  );
  return { whole, input };
}

const rating = (score: number | null) => (score === null ? "not rated" : (score / 10).toFixed(1));

/** All weaknesses. There can be hundreds, so they are only fetched on demand. */
function list(cube: Cube): HTMLElement {
  const place = element("div", {}, "Reading …");
  const whole = element("details", {}, element("summary", {}, "Show all known weaknesses"), place);
  whole.addEventListener("toggle", () => {
    if (!whole.open) return;
    text({ ask: "care", cube: cube.name, data: true })
      .then((said) => {
        const all = JSON.parse(said) as Weakness[];
        const rows = all.map((one) => [
          element("span", {}, rating(one.score), " ", one.noted ? null : badge("new", "warn")),
          element("span", { title: one.about }, one.id),
          `${one.component} ${one.version}`,
          one.fixed ? `solved in ${one.fixed}` : "no version without it yet",
        ]);
        place.replaceChildren(
          table(["Score", "Name", "Package", ""], rows, "No weakness of its packages is known."),
        );
      })
      .catch(tell);
  });
  return whole;
}

function settings(cube: Cube, overview: Overview, refresh: () => void): HTMLElement {
  const { care } = cube.care ?? {};
  const versions = choice("Newer versions of its image", VERSIONS, care?.versions ?? "show");
  const severity = choice("Weaknesses that matter", SEVERITIES, care?.severity ?? "critical");
  const weakness = choice("If there is a new one of these", REACTIONS, care?.weakness ?? "tell");
  const behavior = choice("If it does something strange", REACTIONS, care?.behavior ?? "tell");
  const account = field("Account at the registry", { value: care?.account ?? "" }, "Only for images that are not public");
  const secrets = overview.server.secrets.map(({ name }): [string, string] => [name, name]);
  const secret = choice("Secret with its password", [["", "none"], ...secrets], care?.secret ?? "");
  const save = async () => {
    const order = {
      order: "setCare",
      cube: cube.name,
      versions: versions.input.value,
      severity: severity.input.value,
      weakness: weakness.input.value,
      behavior: behavior.input.value,
      account: account.input.value.trim(),
      secret: secret.input.value,
    };
    if (await give(order, `Care for ${cube.name}`)) refresh();
  };
  const parts = [versions, severity, weakness, behavior, account, secret].map((one) => one.whole);
  return extra("Decide what happens by itself", "Look at what will happen", parts, save);
}

function versions(cube: Cube, refresh: () => void): string | HTMLElement {
  const care = cube.care;
  if (!care?.checked && !care?.newer) return "not checked yet";
  if (care.trouble) return `unknown: ${care.trouble}`;
  if (!care.followed) return "fixed, its origin is no name that could lead to a newer one";
  if (!care.newer) return "it is the newest one under its name";
  const install = () =>
    give({ order: "installNewest", cube: cube.name }, `Update ${cube.name}`).then(refresh);
  return element(
    "span",
    { title: care.newer },
    `there is a newer one, ${short(care.newer)} `,
    button("Install it", install, "plain"),
  );
}

/** The part of the page of a Cube. */
export function careOf(cube: Cube, overview: Overview, refresh: () => void): HTMLElement | string {
  const { care } = cube;
  if (!care || cube.state === "new") return "";
  const known = () =>
    give({ order: "noteFindings", cube: cube.name }, `Findings of ${cube.name}`).then(refresh);
  const open = [...care.notices.map((one) => one.text), ...(care.open ? [care.open] : [])];
  const count = `${care.all} known, ${care.critical} of them critical and ${care.high} high`;
  return section(
    "Versions and weaknesses",
    open.length
      ? notice("bad", element("pre", {}, open.join("\n")), button("I know about it", known, "plain"))
      : null,
    care.attempt?.failure
      ? notice("warn", `The newer version was not installed: ${care.attempt.failure}`)
      : null,
    facts([
      ["Image", care.source ?? null],
      ["Version", versions(cube, refresh)],
      ["Weaknesses", care.unclear ? `unknown: ${care.unclear}` : care.checked ? count : "not checked yet"],
      ["Checked", care.checked ? moment(care.checked) : null],
      ["Problem", care.failure],
    ]),
    care.all ? list(cube) : null,
    settings(cube, overview, refresh),
  );
}

/** The part of the page of the images: when all of them are checked. */
export function checks({ server }: Overview, refresh: () => void): HTMLElement {
  const { care } = server;
  const time = field("Every day at", { type: "time", value: care.time ?? "04:10", required: true });
  const order = (order: { order: string; [field: string]: unknown }, title: string) => () => give(order, title).then(refresh);
  const plan = () =>
    give({ order: "setCarePlan", time: time.input.value }, "Check images every day").then(refresh);
  const state = care.running
    ? `under way: ${care.detail ?? "beginning"}`
    : care.failure
      ? `not complete: ${care.failure}`
      : care.latest
        ? "complete"
        : "not yet";
  return section(
    "Checks of images in use",
    element(
      "p",
      { class: "quiet" },
      "Every day, osv.dev is asked for new weaknesses, and the registries for newer versions. What happens then is decided on the page of each Cube.",
    ),
    facts([
      ["When", care.time ? `every day at ${care.time}` : "never"],
      ["Latest", care.latest ? `${moment(care.latest)}, ${state}` : state],
    ]),
    element(
      "div",
      { class: "buttons left" },
      care.running ? null : button("Check now", order({ order: "checkImages" }, "Check images")),
      care.time
        ? button("Do not check any more", order({ order: "setCarePlan", time: "off" }, "End the checks"), "plain")
        : null,
    ),
    extra("Change the time", "Look at what will happen", [time.whole], plan),
  );
}

/** What is worth a line on the first page. */
export function findings({ server }: Overview): Node[] {
  const all: Node[] = [];
  for (const { name, care } of server.cubes) {
    if (!care) continue;
    const link = element("a", { href: `#cube/${name}` }, "Look at it");
    const [strange] = care.notices;
    if (strange) all.push(notice("bad", `${name}: ${strange.text}. `, link, "."));
    else if (care.open && care.care.weakness !== "off") {
      all.push(notice("warn", `${name}: ${care.open}. `, link, "."));
    } else if (care.newer) all.push(notice("", `${name}: there is a newer version of its image. `, link, "."));
  }
  return all;
}
