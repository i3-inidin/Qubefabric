// Passwords and other secrets that Cubes get. Their content is never shown.

import { moment } from "./format.js";
import { give } from "./orders.js";
import { button, element, field, section, table } from "./page.js";
import type { Overview, Secret } from "./server.js";

/** Characters that no program and no address misunderstands. */
const LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
const LENGTH = 32;

/** A password that nobody can guess. */
export function random(): string {
  // Numbers beyond the last complete round would make some letters more likely.
  const limit = 256 - (256 % LETTERS.length);
  let word = "";
  while (word.length < LENGTH) {
    const [number = 255] = crypto.getRandomValues(new Uint8Array(1));
    if (number < limit) word += LETTERS[number % LETTERS.length];
  }
  return word;
}

/**
 * A part that stores a secret. `stored` learns its name. It may lie inside of a
 * form without being part of it: no form has the name that its inputs give.
 */
export function secretForm(title: string, stored: (name: string) => void): HTMLElement {
  const apart = { form: "none", required: true };
  const name = field(
    "Name of the secret",
    { ...apart, placeholder: "db-password" },
    "Lowercase letters, digits and -",
  );
  const value = field("Content", { ...apart, type: "password" }, "It is never shown again");
  const make = () => {
    value.input.value = random();
    value.input.type = "text";
  };
  const send = async () => {
    if (!name.input.reportValidity() || !value.input.reportValidity()) return;
    const secret = name.input.value.trim();
    const order = { order: "setSecret", name: secret, value: value.input.value };
    if (await give(order, `Store ${secret}`)) {
      value.input.value = "";
      value.input.type = "password";
      stored(secret);
    }
  };
  return element(
    "details",
    {},
    element("summary", {}, title),
    element("div", { class: "fields" }, name.whole, value.whole),
    element(
      "div",
      { class: "buttons left" },
      button("Store it", send),
      button("Make up a random one", make, "plain"),
    ),
  );
}

/** All secrets of the server. */
export function secretsSection(overview: Overview, refresh: () => void): HTMLElement {
  const remove = (secret: Secret) => () =>
    give({ order: "removeSecret", name: secret.name }, `Delete ${secret.name}`).then(refresh);
  const rows = overview.server.secrets.map((secret) => [
    secret.name,
    secret.changed === null ? "damaged, please set it again" : moment(secret.changed),
    secret.cubes.join(", ") || "no Cube",
    secret.cubes.length ? null : button("Delete", remove(secret), "danger"),
  ]);
  return section(
    "Secrets",
    element(
      "p",
      { class: "quiet" },
      "Passwords and keys for Cubes. A Cube only gets those that its settings name.",
    ),
    table(["Name", "Set", "Used by", ""], rows, "There are no secrets."),
    secretForm("Store a secret, or replace one", refresh),
  );
}
