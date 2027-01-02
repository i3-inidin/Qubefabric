// The settings of a Cube: what its manifest says, as a form.

import { type Check, type Given, files, health, type Schedule, times } from "./additions.js";
import { chooser } from "./choice.js";
import { type Extends, extension } from "./extension.js";
import { type Machine, machineSettings } from "./machine.js";
import { area, element, field, section } from "./page.js";
import { fields, type Row, read, rows, show } from "./rows.js";
import { secretForm } from "./secrets.js";
import type { Overview } from "./server.js";
import type { Sheet } from "./sheets.js";
import { placeField } from "./space.js";

/** What a manifest can say. */
export interface Manifest {
  version: number;
  image: string;
  label: string;
  command?: string[] | null;
  environment?: Record<string, string>;
  secrets?: { name: string; variable?: string | null }[];
  user?: string | null;
  memoryMib: number;
  cpuPercent: number;
  processes: number;
  writable?: Folder[];
  volumes?: Kept[];
  stopTimeoutSeconds: number;
  restart?: boolean;
  needs?: string[];
  files?: Given[];
  diskMibPerSecond?: number | null;
  networkMbitPerSecond?: number | null;
  outputMib?: number | null;
  health?: Check | null;
  schedule?: Schedule | null;
  machine?: Machine | null;
  extends?: Extends | null;
}

interface Folder {
  path: string;
  sizeMib: number;
}

/** A volume. Without a partition, it goes where volumes usually go. */
type Kept = Folder & { name: string; partition?: string | null };

/** Labels that this server can protect, and what for. */
const LABELS = [
  ["L1", "L1 · public or uncritical data"],
  ["L2", "L2 · internal data, with a kernel of its own"],
] as const;

/** What a new Cube gets unless somebody chooses otherwise. */
const USUAL = { memoryMib: 256, cpuPercent: 100, processes: 100, stopTimeoutSeconds: 30 };

function folder(before?: Folder): Row<Folder> {
  const path = field("Folder in the Cube", {
    value: before?.path ?? "",
    placeholder: "/tmp",
    required: true,
  });
  const room = field("MiB", {
    type: "number",
    min: 1,
    value: before?.sizeMib ?? 16,
    required: true,
  });
  return {
    whole: fields(path.whole, room.whole),
    value: () => ({ path: path.input.value.trim(), sizeMib: room.input.valueAsNumber }),
  };
}

function volume(overview: Overview, before?: Kept): Row<Kept> {
  const name = field("Name", { value: before?.name ?? "data", required: true });
  const rest = folder(before ?? { path: "", sizeMib: 1024 });
  const place = placeField(overview, false, before?.partition);
  return {
    whole: fields(name.whole, ...rest.whole.childNodes, place.whole),
    value: () => ({ name: name.input.value.trim(), ...rest.value(), ...place.value() }),
  };
}

function variable(before?: [string, string]): Row<[string, string]> {
  const name = field("Variable", { value: before?.[0] ?? "", required: true });
  const lines = before?.[1].includes("\n") ? area("Value", 4) : undefined;
  if (lines && before) {
    lines.input.value = before[1];
    lines.input.required = false;
  }
  const value = lines ?? field("Value", { value: before?.[1] ?? "" });
  return {
    whole: fields(name.whole, value.whole),
    value: () => [name.input.value.trim(), value.input.value],
  };
}

type Secret = { name: string; variable?: string | null };

function secret(known: string[], before?: Secret): Row<Secret> {
  const names = before && !known.includes(before.name) ? [before.name, ...known] : known;
  const name = chooser("Secret", names);
  if (before) name.input.value = before.name;
  const target = field(
    "As the variable",
    { value: before?.variable ?? "" },
    "It is always there as the file /run/secrets/ with its name",
  );
  return {
    whole: fields(name.whole, target.whole),
    value: () => {
      const variable = target.input.value.trim();
      return { name: name.input.value, ...(variable ? { variable } : {}) };
    },
  };
}

function needed(known: string[], before?: string): Row<string> {
  const names = before && !known.includes(before) ? [before, ...known] : known;
  const name = chooser("Cube", names);
  if (before) name.input.value = before;
  return { whole: fields(name.whole), value: () => name.input.value };
}

/** The settings as a form. `values` returns them, except for the image. */
export function settings(name: string, before: Omit<Manifest, "image"> | undefined, overview: Overview) {
  if (before?.machine) return machineSettings(name, before, overview);
  const { server } = overview;
  const number = (label: string, value: number, min: number, hint = "") =>
    field(label, { type: "number", value, min, required: true }, hint);
  const usual = before ?? USUAL;
  const memory = number("Memory in MiB", usual.memoryMib, 16);
  const processor = number(
    "Processor in percent",
    usual.cpuPercent,
    1,
    "100 is one complete core",
  );
  const processes = number("Processes", usual.processes, 1);
  const patience = number("Seconds for an orderly stop", usual.stopTimeoutSeconds, 1);
  const command = area(
    "Command",
    3,
    "",
    "Program and arguments, one per line. Empty: as set in the image",
  );
  command.input.required = false;
  command.input.value = before?.command ? show(before.command) : "";
  const label = element(
    "select",
    {},
    ...LABELS.map(([value, words]) => element("option", { value }, words)),
  );
  label.value = before?.label ?? "L1";
  const user = field("User", { value: before?.user ?? "" }, "Name or number from the image");
  const limit = (label: string, value?: number | null) =>
    field(label, { type: "number", value: value ?? "", min: 1 }, "In each direction. Empty: no limit");
  const disk = limit("Disk in MiB per second", before?.diskMibPerSecond);
  const network = limit("Network in Mbit per second", before?.networkMbitPerSecond);
  const output = field(
    "Output in MiB",
    { type: "number", value: before?.outputMib ?? "", min: 2, max: 10240 },
    "So much of its latest output is kept. Empty: 2",
  );
  const given = files(before?.files);
  const check = health(before?.health);
  const time = times(before?.schedule, before?.restart ?? true);
  const environment = rows(
    "Add a variable",
    Object.entries(before?.environment ?? {}),
    variable,
  );
  const known = server.secrets.map((one) => one.name);
  const secrets = rows("Add a secret", before?.secrets ?? [], (one?: Secret) => secret(known, one));
  const writable = rows("Add a temporary folder", before?.writable ?? [], folder);
  const volumes = rows("Add a volume", before?.volumes ?? [], (one?: Kept) => volume(overview, one));
  const belongs = extension(name, before?.extends, overview);
  const others = server.cubes.map((cube) => cube.name).filter((other) => other !== name);
  const needs = rows("Add a Cube", before?.needs ?? [], (one?: string) => needed(others, one));
  const stored = (secret: string) => {
    if (!known.includes(secret)) known.push(secret);
    if (!secrets.values().some(({ name }) => name === secret)) secrets.add({ name: secret });
  };
  const quiet = (words: string) => element("p", { class: "quiet" }, words);
  const order = others.length
    ? [section("Needs", quiet("Cubes that start before it and stop after it."), needs.whole)]
    : [];
  return {
    sheets: [
      ["Program", [section("Program", fields(command.whole, user.whole, patience.whole)), time.whole, ...order]],
      [
        "Variables and files",
        [
          section("Variables", quiet("They replace those of the image."), environment.whole),
          section(
            "Secrets",
            quiet("Passwords do not belong into variables: those can be read by everybody here."),
            secrets.whole,
            secretForm("Store a new secret", stored),
          ),
          given.whole,
        ],
      ],
      [
        "Data",
        [
          section(
            "Data",
            quiet("Volumes are encrypted and kept. They need a KMS."),
            volumes.whole,
            quiet("Temporary folders are empty after every start."),
            writable.whole,
          ),
          ...(belongs.whole ? [belongs.whole] : []),
        ],
      ],
      ["Health", [check.whole]],
      [
        "Protection and limits",
        [
          section(
            "Protection",
            quiet("L2 separates it better from the server. It takes 64 MiB more and is a bit slower."),
            fields(element("label", {}, element("span", {}, "Label"), label)),
          ),
          section(
            "Limits",
            fields(memory.whole, processor.whole, processes.whole, disk.whole, network.whole, output.whole),
          ),
        ],
      ],
    ] satisfies Sheet[],
    values: (): Omit<Manifest, "image"> => {
      const checked = check.value();
      return {
        version: 1,
        label: label.value,
        ...(command.input.value.trim() ? { command: read(command.input.value) } : {}),
        environment: Object.fromEntries(environment.values()),
        secrets: secrets.values(),
        ...(user.input.value.trim() ? { user: user.input.value.trim() } : {}),
        memoryMib: memory.input.valueAsNumber,
        cpuPercent: processor.input.valueAsNumber,
        processes: processes.input.valueAsNumber,
        writable: writable.values(),
        volumes: volumes.values(),
        stopTimeoutSeconds: patience.input.valueAsNumber,
        needs: needs.values(),
        files: given.values(),
        ...(disk.input.value ? { diskMibPerSecond: disk.input.valueAsNumber } : {}),
        ...(network.input.value ? { networkMbitPerSecond: network.input.valueAsNumber } : {}),
        ...(output.input.value ? { outputMib: output.input.valueAsNumber } : {}),
        ...(checked ? { health: checked } : {}),
        ...time.value(),
        ...belongs.value(),
      };
    },
  };
}
