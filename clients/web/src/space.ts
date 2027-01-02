// What is known about disks and partitions, for all pages that need it.

import { choice, element, tell } from "./page.js";
import { data, type Overview } from "./server.js";

/** A part of a disk. */
export interface Piece {
  /** Its name for an order. */
  name: string;
  sizeMib: number;
  state: "used" | "ours" | "idle" | "free";
  /** Kind and name of what lies on it. */
  holds: string;
  /** Where the system shows it. */
  at: string[];
}

/** A disk. */
export interface Device {
  path: string;
  model: string;
  sizeMib: number;
  solid: boolean;
  /** Whether the system has joined it from several. */
  joined: boolean;
  /** Whether all of it can be taken. */
  whole: boolean;
  pieces: Piece[];
}

/** A partition. */
export interface Partition {
  name: string;
  sizeMib: number;
  freeMib: number | null;
  folder: string;
  open: boolean;
  mirrored: boolean;
  disks: string[];
  /** How much of a mirror is the same on both disks. */
  percent: number | null;
  trouble: string | null;
  uses: string[];
}

/** Everything about them. */
export interface Space {
  devices: Device[];
  /** Packages that are installed first. */
  missing: string[];
  space: {
    sizeMib: number;
    freeMib: number;
    missing: number;
    pieces: { path: string; disk: string; sizeMib: number; freeMib: number }[];
  } | null;
  partitions: Partition[];
  /** Name of the partition for each use. Nothing stands for the server's own disk. */
  cubes: string | null;
  machines: string | null;
  backups: string | null;
  logs: string | null;
  /** The latest volume that was moved. */
  moving: {
    about: string;
    running: boolean;
    detail: string;
    failure: string | null;
  } | null;
}

/** What was seen last. Nobody has to look at an empty page in the meantime. */
let latest: Space | null = null;

/** Shows something about the disks. They may be slow, so it comes a bit later. */
export function withSpace(show: (space: Space) => Node[]): HTMLElement {
  const wait = element("p", { class: "quiet" }, "Looking at the disks …");
  const whole = element("div", {}, ...(latest ? show(latest) : [wait]));
  data<Space>({ ask: "storage" })
    .then((space) => {
      const same = JSON.stringify(space) === JSON.stringify(latest);
      latest = space;
      if (!same || whole.contains(wait)) whole.replaceChildren(...show(space));
    })
    .catch(tell);
  return whole;
}

const OWN = "The disk of the server itself";

/** Chooses the partition for a new volume. Nothing to choose, nothing to see. */
export function placeField({ server }: Overview, machine: boolean, before?: string | null) {
  const { names, cubes, machines } = server.partitions;
  const usual = (machine ? machines : cubes) ?? OWN.toLowerCase();
  const known = before && !names.includes(before) ? [before, ...names] : names;
  const input = choice(
    "Partition",
    [["usual", `As usual: ${usual}`], ["own", OWN], ...known.map((one): [string, string] => [`on ${one}`, one])],
    before === undefined || before === null ? "usual" : before === "" ? "own" : `on ${before}`,
  );
  input.whole.hidden = known.length === 0;
  const value = (): { partition?: string } => {
    const chosen = input.input.value;
    if (chosen === "usual") return {};
    return { partition: chosen === "own" ? "" : chosen.slice(3) };
  };
  return { whole: input.whole, value };
}

/** The partition that a template is meant for, chosen on another page. */
let meant: { partition: string; sizeMib: number } | null = null;

export function intend(partition: string, sizeMib: number): void {
  meant = { partition, sizeMib };
}

/** Name and room of it, as long as it exists. */
export function intended({ server }: Overview) {
  return meant && server.partitions.names.includes(meant.partition) ? meant : null;
}
