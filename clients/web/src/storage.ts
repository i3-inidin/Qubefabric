// Volumes, secrets, the key management service and the logs.

import { size } from "./format.js";
import { give } from "./orders.js";
import { area, button, element, extra, facts, field, section, table } from "./page.js";
import { secretsSection } from "./secrets.js";
import { type Overview, text } from "./server.js";

function kms(overview: Overview, refresh: () => void): HTMLElement {
  const current = overview.server.kms;
  const answer = element("pre", {});
  const address = field("Address", { type: "url", placeholder: "https://kms.example.org:8200" });
  const key = field("Name of the key", {});
  for (const { input } of [address, key]) input.required = true;
  const authority = area("Certificate of the KMS", 5, "-----BEGIN …");
  if (current) {
    address.input.value = current.address;
    key.input.value = current.key;
  }
  const connect = () =>
    give(
      {
        order: "setKms",
        address: address.input.value.trim(),
        authority: authority.input.value,
        key: key.input.value.trim(),
      },
      "Connect to a KMS",
    ).then(refresh);
  const ask = (question: string) => async () => {
    answer.textContent = "Asking …";
    answer.textContent = await text({ ask: question }).catch((error: Error) => error.message);
  };
  return section(
    "Key management service",
    current
      ? facts([["Address", current.address], ["Key", current.key]])
      : element("p", { class: "quiet" }, "Not connected. Cubes with volumes cannot start."),
    element(
      "div",
      { class: "buttons left" },
      current ? button("Try the connection", ask("kms"), "plain") : null,
      button("Show the certificate of this server", ask("kmsCertificate"), "plain"),
    ),
    answer,
    extra(
      current ? "Change the connection" : "Connect",
      "Look at what will happen",
      [address.whole, key.whole, authority.whole],
      connect,
    ),
  );
}

/** The page. */
export function storagePage(overview: Overview, refresh: () => void): Node[] {
  const { volumes, logs } = overview.server;
  const change = (order: { order: string; [field: string]: unknown }, title: string) => () =>
    give(order, title).then(refresh);
  const data = volumes.map(({ cube, name, sizeMib, filledMib, inUse, key }) => [
    cube,
    name,
    filledMib === null ? size(sizeMib) : `${size(filledMib)} of ${size(sizeMib)}`,
    inUse ? "in use" : "closed",
    key,
    inUse
      ? null
      : button(
          "Delete",
          change({ order: "deleteVolume", cube, volume: name }, `Delete ${name} of ${cube}`),
          "danger",
        ),
  ]);
  const place = field("Folder on another disk", { placeholder: "/srv/logs", required: true });
  return [
    element("h1", {}, "Storage"),
    section(
      "Volumes",
      table(["Cube", "Name", "Size", "", "Key", ""], data, "There are no volumes."),
    ),
    secretsSection(overview, refresh),
    kms(overview, refresh),
    section(
      "Logs",
      facts([["Folder", element("code", {}, logs.folder || "unknown")], ["Room", logs.detail]]),
      extra("Move them", "Look at what will happen", [place.whole], () =>
        change({ order: "moveLogs", to: place.input.value.trim() }, "Move the logs")(),
      ),
    ),
  ];
}
