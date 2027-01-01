// Volumes, secrets, the key management service and the logs.

import { size } from "./format.js";
import { give } from "./orders.js";
import { badge, button, element, extra, facts, field, section, table } from "./page.js";
import { kmsSection } from "./kms.js";
import { forwarding, keeping } from "./logs.js";
import { rootFolder } from "./root.js";
import { secretsSection } from "./secrets.js";
import type { Overview } from "./server.js";

/** The page. */
export function storagePage(overview: Overview, refresh: () => void): Node[] {
  const { volumes, logs, storage } = overview.server;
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
  const place = field(
    "Name of the folder",
    { value: "logs", required: true },
    `It is created in ${storage}`,
  );
  return [
    element("h1", {}, "Storage"),
    section(
      "Volumes",
      table(["Cube", "Name", "Size", "State", "Key", ""], data, "There are no volumes."),
      volumes.length
        ? element(
            "p",
            { class: "quiet" },
            "For more room, press Change on the page of the Cube and choose a larger size.",
          )
        : null,
    ),
    secretsSection(overview, refresh),
    kmsSection(overview, refresh),
    section(
      "Folder for backups and logs",
      element(
        "p",
        { class: "quiet" },
        "Backups and logs get folders of their own in it. Best on another disk than the server.",
      ),
      rootFolder(refresh),
    ),
    section(
      "Logs",
      facts([["Folder", element("code", {}, logs.folder || "unknown")], ["Room", logs.detail]]),
      extra("Move them", "Look at what will happen", [place.whole], () =>
        change({ order: "moveLogs", to: place.input.value.trim() }, "Move the logs")(),
      ),
    ),
    keeping(overview, refresh),
    forwarding(overview, refresh),
  ];
}
