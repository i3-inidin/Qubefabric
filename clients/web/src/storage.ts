// Volumes, the key management service, trusted image keys and the logs.

import { short, size } from "./format.js";
import { give } from "./orders.js";
import { button, element, facts, field, section, table } from "./page.js";
import { type Overview, text } from "./server.js";

function area(label: string): { whole: HTMLElement; input: HTMLTextAreaElement } {
  const input = element("textarea", {
    rows: 5,
    required: true,
    spellcheck: "false",
    placeholder: "-----BEGIN …",
  });
  return { whole: element("label", { class: "all" }, element("span", {}, label), input), input };
}

/** A part that is opened when needed. */
function extra(title: string, label: string, inputs: Node[], work: () => unknown): HTMLElement {
  const form = element("form", { class: "fields" }, ...inputs);
  const send = button(label, () => (form.reportValidity() ? work() : undefined));
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(element("div", { class: "all" }, send));
  return element("details", {}, element("summary", {}, title), form);
}

function kms(overview: Overview, refresh: () => void): HTMLElement {
  const current = overview.server.kms;
  const answer = element("pre", {});
  const address = field("Address", { type: "url", placeholder: "https://kms.example.org:8200" });
  const key = field("Name of the key", {});
  for (const { input } of [address, key]) input.required = true;
  const authority = area("Certificate of the KMS");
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
  const { volumes, keys, logs } = overview.server;
  const change = (order: { order: string; [field: string]: unknown }, title: string) => () =>
    give(order, title).then(refresh);
  const data = volumes.map(({ cube, name, sizeMib, inUse, key }) => [
    cube,
    name,
    size(sizeMib),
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
  const trusted = keys.map((key) => [
    element("code", { title: key }, short(key)),
    button("Distrust", change({ order: "distrustKey", key }, "Distrust a key"), "danger"),
  ]);
  const key = area("Public key");
  const place = field("Folder on another disk", { placeholder: "/srv/logs", required: true });
  return [
    element("h1", {}, "Storage and keys"),
    section(
      "Volumes",
      table(["Cube", "Name", "Size", "", "Key", ""], data, "There are no volumes."),
    ),
    kms(overview, refresh),
    section(
      "Trusted image keys",
      table(["Key", ""], trusted, "No key is trusted, so no image can be started."),
      extra("Trust another key", "Look at what will happen", [key.whole], () =>
        change({ order: "trustKey", key: key.input.value }, "Trust a key")(),
      ),
    ),
    section(
      "Logs",
      facts([["Folder", element("code", {}, logs.folder || "unknown")], ["Room", logs.detail]]),
      extra("Move them", "Look at what will happen", [place.whole], () =>
        change({ order: "moveLogs", to: place.input.value.trim() }, "Move the logs")(),
      ),
    ),
  ];
}
