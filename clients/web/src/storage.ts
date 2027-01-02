// Disks, partitions, volumes, secrets and the key management service.

import { disksPart } from "./disks.js";
import { size } from "./format.js";
import { give } from "./orders.js";
import { badge, button, choice, element, notice, section, table } from "./page.js";
import { kmsSection } from "./kms.js";
import { partitionsPart, usePart } from "./partitions.js";
import { rootFolder } from "./root.js";
import { secretsSection } from "./secrets.js";
import type { Overview, Volume } from "./server.js";
import { withSpace } from "./space.js";

const OWN = "the disk of the server";

/** Takes a volume to another partition. */
function move({ cube, name, partition }: Volume, names: string[], refresh: () => void): HTMLElement {
  const places: [string, string][] = [["", OWN], ...names.map((one): [string, string] => [one, one])];
  const others = places.filter(([place]) => place !== (partition ?? ""));
  const to = choice("To", others, others[0]?.[0] ?? "");
  const send = button("Move it", () =>
    give(
      { order: "moveVolume", cube, volume: name, partition: to.input.value },
      `Move ${name} of ${cube}`,
    ).then(refresh),
  );
  return section(
    `Move ${name} of ${cube}`,
    element("div", { class: "fields" }, to.whole, element("div", { class: "all" }, send)),
  );
}

/** How far the latest move is. */
function moving(): HTMLElement {
  return withSpace(({ moving: one }) => {
    if (!one) return [];
    const words = `Latest move: ${one.about}, ${one.failure ?? one.detail}`;
    return [notice(one.failure ? "bad" : one.running ? "warn" : "good", words)];
  });
}

function volumesSection(overview: Overview, refresh: () => void): HTMLElement {
  const { volumes, partitions } = overview.server;
  const slot = element("div", {});
  const change = (order: { order: string; [field: string]: unknown }, title: string) => () =>
    give(order, title).then(refresh);
  const data = volumes.map((volume) => {
    const { cube, name, sizeMib, filledMib, inUse, partition, key } = volume;
    const away = button("Move", () => slot.replaceChildren(move(volume, partitions.names, refresh)), "plain");
    return [
    element("a", { href: cube === "ingress" ? "#ingress" : `#cube/${cube}`, class: "name" }, cube),
    name,
    filledMib === null ? size(sizeMib) : `${size(filledMib)} of ${size(sizeMib)}`,
    inUse ? badge("in use", "good") : badge("closed", ""),
    partition ?? OWN,
    element("code", {}, key),
    inUse
      ? null
      : element(
          "div",
          { class: "buttons left" },
          partitions.names.length || partition ? away : null,
          button(
            "Delete",
            change({ order: "deleteVolume", cube, volume: name }, `Delete ${name} of ${cube}`),
            "danger",
          ),
        ),
    ];
  });
  return section(
    "Volumes",
    table(["Cube", "Name", "Size", "State", "Place", "Key", ""], data, "There are no volumes."),
    slot,
    partitions.names.length ? moving() : null,
    volumes.length
      ? element(
          "p",
          { class: "quiet" },
          "For more room, press Change on the page of the Cube and choose a larger size. To move or delete a volume, stop its Cube first.",
        )
      : null,
  );
}

function folder(refresh: () => void): HTMLElement {
  return section(
    "Folder for backups and logs",
    element(
      "p",
      { class: "quiet" },
      "Backups and logs get folders of their own in it. Best on another disk than the server.",
    ),
    rootFolder(refresh),
  );
}

/** One of its pages. */
export function storagePage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const parts: Record<string, () => HTMLElement> = {
    disks: () => disksPart(refresh),
    use: () => usePart(refresh),
    volumes: () => volumesSection(overview, refresh),
    secrets: () => secretsSection(overview, refresh),
    kms: () => kmsSection(overview, refresh),
    folder: () => folder(refresh),
  };
  const part = parts[sub] ?? (() => partitionsPart(refresh));
  return [element("h1", {}, "Storage"), part()];
}
