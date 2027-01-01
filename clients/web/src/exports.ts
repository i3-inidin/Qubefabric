// Cubes that go to another server, or come from one.

import { chooser } from "./choice.js";
import { moment, size } from "./format.js";
import { give } from "./orders.js";
import { button, element, extra, field, section, table } from "./page.js";
import { random } from "./secrets.js";
import type { Cube, Overview } from "./server.js";

/** A folder with one Cube in it. */
export interface Export {
  name: string;
  ended: number;
  host: string;
  cubes: string[];
  filledMib: number;
}

const SCOPES: [string, string][] = [
  ["everything", "Everything, with its volumes"],
  ["settings", "Only its settings and its image"],
  ["nothing", "Nothing"],
];

function hand(overview: Overview, refresh: () => void): HTMLElement {
  const cube = chooser(
    "Cube",
    overview.server.cubes.map(({ name }) => name),
  );
  const passphrase = field(
    "Passphrase",
    { type: "password", required: true, minlength: 12, autocomplete: "new-password" },
    "At least 12 characters. Keep it: nobody can open the export without it",
  );
  const make = () => {
    passphrase.input.value = random();
    passphrase.input.type = "text";
  };
  const send = async () => {
    const order = {
      order: "exportCube",
      cube: cube.input.value,
      passphrase: passphrase.input.value,
    };
    if (await give(order, `Export ${cube.input.value}`)) refresh();
  };
  const made = element("div", { class: "all" }, button("Make up a random one", make, "plain"));
  const parts = [cube.whole, passphrase.whole, made];
  return extra("Export a Cube", "Look at the export", parts, send);
}

function take(all: Export[], refresh: () => void): HTMLElement {
  const which = chooser(
    "Export",
    all.map(({ name }) => name),
  );
  const name = field(
    "Name of the Cube here",
    { required: true, pattern: "[a-z][a-z0-9\\-]*", value: all[0]?.cubes[0] ?? "" },
    "No Cube may have it yet",
  );
  which.input.addEventListener("change", () => {
    const chosen = all.find((one) => one.name === which.input.value);
    name.input.value = chosen?.cubes[0] ?? "";
  });
  const passphrase = field("Its passphrase", { type: "password", required: true });
  const send = async () => {
    const order = {
      order: "importCube",
      export: which.input.value,
      name: name.input.value.trim(),
      passphrase: passphrase.input.value,
    };
    if (await give(order, `Import ${order.name}`)) refresh();
  };
  const parts = [which.whole, name.whole, passphrase.whole];
  return extra("Import a Cube", "Look at the import", parts, send);
}

/** All exports, and the ways to make and to use one. */
export function exportsSection(
  all: Export[],
  overview: Overview,
  refresh: () => void,
): HTMLElement {
  const remove = (name: string) => () =>
    give({ order: "deleteExport", export: name }, `Delete ${name}`).then(refresh);
  const rows = all.map((one) => [
    one.name,
    one.cubes.join(", "),
    one.host,
    moment(one.ended),
    size(one.filledMib),
    button("Delete", remove(one.name), "danger"),
  ]);
  return section(
    "Take a Cube to another server",
    element(
      "p",
      { class: "quiet" },
      "An export is a folder with one Cube: its settings, image, volumes and secrets. Copy it " +
        "into the folder ",
      element("code", {}, `${overview.server.storage}/exports`),
      " of the other server, and import it there.",
    ),
    table(["Name", "Cube", "Server", "Made", "In volumes", ""], rows, "There are no exports."),
    overview.server.cubes.length ? hand(overview, refresh) : null,
    all.length ? take(all, refresh) : null,
  );
}

/** What of a Cube belongs into backups. */
export function scopeOf(cube: Cube, refresh: () => void): HTMLElement {
  const input = element(
    "select",
    {},
    ...SCOPES.map(([value, words]) => element("option", { value }, words)),
  );
  input.value = cube.backup ?? "everything";
  const send = async () => {
    const order = { order: "setBackupScope", cube: cube.name, scope: input.value };
    if (await give(order, `Backups of ${cube.name}`)) refresh();
  };
  return section(
    "Backups",
    element(
      "form",
      { class: "fields" },
      element("label", {}, element("span", {}, "What belongs into them"), input),
    ),
    element("div", { class: "buttons left" }, button("Save for backups", send, "plain")),
  );
}
