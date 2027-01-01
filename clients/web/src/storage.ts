// Volumes, secrets, the key management service and the logs.

import { size } from "./format.js";
import { give } from "./orders.js";
import { badge, button, element, section, table } from "./page.js";
import { kmsSection } from "./kms.js";
import { rootFolder } from "./root.js";
import { secretsSection } from "./secrets.js";
import type { Overview } from "./server.js";

function volumesSection(overview: Overview, refresh: () => void): HTMLElement {
  const { volumes } = overview.server;
  const change = (order: { order: string; [field: string]: unknown }, title: string) => () =>
    give(order, title).then(refresh);
  const data = volumes.map(({ cube, name, sizeMib, filledMib, inUse, key }) => [
    element("a", { href: cube === "ingress" ? "#ingress" : `#cube/${cube}`, class: "name" }, cube),
    name,
    filledMib === null ? size(sizeMib) : `${size(filledMib)} of ${size(sizeMib)}`,
    inUse ? badge("in use", "good") : badge("closed", ""),
    element("code", {}, key),
    inUse
      ? null
      : button(
          "Delete",
          change({ order: "deleteVolume", cube, volume: name }, `Delete ${name} of ${cube}`),
          "danger",
        ),
  ]);
  return section(
    "Volumes",
    table(["Cube", "Name", "Size", "State", "Key", ""], data, "There are no volumes."),
    volumes.length
      ? element(
          "p",
          { class: "quiet" },
          "For more room, press Change on the page of the Cube and choose a larger size.",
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
    secrets: () => secretsSection(overview, refresh),
    kms: () => kmsSection(overview, refresh),
    folder: () => folder(refresh),
  };
  const part = parts[sub] ?? (() => volumesSection(overview, refresh));
  return [element("h1", {}, "Storage"), part()];
}
