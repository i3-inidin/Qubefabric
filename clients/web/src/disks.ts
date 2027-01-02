// The disks of the server, and what Qubefabric may use of them.

import { size } from "./format.js";
import { give } from "./orders.js";
import { badge, button, element, notice, section, table } from "./page.js";
import { type Device, type Piece, type Space, withSpace } from "./space.js";

const STATES: Record<Piece["state"], [string, string]> = {
  used: ["in use", ""],
  ours: ["for partitions", "good"],
  idle: ["not in use", "warn"],
  free: ["free", "warn"],
};

/** All parts of a disk next to each other, as wide as they are large. */
function bar(device: Device): HTMLElement {
  const all = device.pieces.map((piece) => {
    const part = element("span", { class: piece.state, title: `${piece.name}, ${size(piece.sizeMib)}` });
    part.style.flexGrow = String(Math.max(piece.sizeMib / device.sizeMib, 0.02));
    return part;
  });
  return element("div", { class: "disk-bar", "aria-hidden": "true" }, ...all);
}

/** The names that the system has for them say little. */
const KINDS: Record<string, string> = {
  linux_raid_member: "one side of a mirror of the system",
  LVM2_member: "a volume group of the system",
  swap: "swap space",
  vfat: "files for the start",
  crypto_LUKS: "encrypted data",
};

function content({ state, holds, at }: Piece): string {
  if (state === "free") return "nothing";
  if (state === "ours") return "partitions of Qubefabric";
  const shown = at.filter((place) => !place.startsWith("["));
  const where = shown.length ? `shown at ${shown.slice(0, 3).join(", ")}` : "";
  const [kind = ""] = holds.split(" ");
  return [KINDS[kind] ?? holds, where].filter(Boolean).join(", ") || (state === "used" ? "something of the system" : "nothing known");
}

function disk(device: Device, { space }: Space, refresh: () => void): HTMLElement {
  const take = (what: string, title: string) =>
    button("Take it", () => give({ order: "takeSpace", what }, title).then(refresh), "plain");
  const work = (piece: Piece): Node | null => {
    if (piece.name === device.path && device.whole) return null;
    if (piece.state === "free") return take(piece.name, "Take the free part");
    if (piece.state === "idle" && piece.sizeMib >= 1024) return take(piece.name, `Take ${piece.name}`);
    const stock = space?.pieces.find(({ path }) => path === piece.name);
    if (!stock || stock.freeMib < stock.sizeMib) return null;
    const order = { order: "returnSpace", what: piece.name };
    return button("Give back", () => give(order, `Give back ${piece.name}`).then(refresh), "plain");
  };
  const rows = device.pieces.map((piece) => [
    element("code", {}, piece.state === "free" ? "free part" : piece.name),
    size(piece.sizeMib),
    content(piece),
    badge(...STATES[piece.state]),
    work(piece),
  ]);
  const kind = device.joined ? "joined by the system from several disks" : device.solid ? "solid-state" : "";
  const whole = button(
    "Take the whole disk",
    () => give({ order: "takeSpace", what: device.path }, `Take all of ${device.path}`).then(refresh),
    "plain",
  );
  return section(
    device.path,
    element("p", { class: "quiet" }, [device.model, size(device.sizeMib), kind].filter(Boolean).join(" · ")),
    bar(device),
    table(["Part", "Size", "Content", "State", ""], rows, "Nothing is known about it."),
    device.whole ? element("div", { class: "buttons left" }, whole) : null,
  );
}

/** All disks. */
export function disksPart(refresh: () => void): HTMLElement {
  return withSpace((space) => {
    const open = space.devices.some(({ pieces }) =>
      pieces.some(({ state, sizeMib }) => state === "free" || (state === "idle" && sizeMib >= 1024)),
    );
    const words = open
      ? "Choose what Qubefabric may use: a free part, a partition or a whole disk. After that, divide it on the page Partitions."
      : "All disks are in use completely. To use a part of a disk for partitions, install the server with a smaller " +
        "partition for the system and leave the rest free. A further disk appears here as soon as it is connected.";
    return [
      notice(open ? "" : "warn", words),
      ...(space.space?.missing
        ? [notice("bad", "A disk with a part of the space for partitions is not there.")]
        : []),
      ...space.devices.map((device) => disk(device, space, refresh)),
    ];
  });
}
