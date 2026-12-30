// The own account with its roles and passkeys, and those of others.

import { give } from "./orders.js";
import { badge, button, element, facts, field, section, table } from "./page.js";
import { type Overview, text } from "./server.js";

const MEANING: Record<string, string> = {
  operation: "Start and stop Cubes",
  "forced-end": "End Cubes by force",
  "image-trust": "Decide whose images are accepted",
  connections: "Decide who may reach whom",
  internet: "Decide what is open to and from the internet",
  keys: "Connect the server to a KMS",
  "data-deletion": "Delete volumes for good",
  logs: "Move the logs",
  accounts: "Decide who may sign in, and how",
};

function roles({ me }: Overview, refresh: () => void): HTMLElement {
  const activate = (role: string) => () =>
    text({ ask: "activate", role, minutes: 60 }).then(refresh);
  const rows = me.roles.map(({ name, minutesLeft }) => [
    name,
    MEANING[name] ?? "",
    minutesLeft === null
      ? button("Activate for 60 minutes", activate(name), "plain")
      : badge(`active for ${minutesLeft} min`, "good"),
  ]);
  return section(
    "Roles",
    element("p", { class: "quiet" }, "Looking is always possible. Changes need an active role."),
    table(["Role", "Allows to", ""], rows, "You hold no role, so you can only look."),
  );
}

function passkeys({ me }: Overview, refresh: () => void): HTMLElement {
  const remove = (name: string) => () =>
    give({ order: "removePasskey", name }, `Remove the passkey ${name}`).then(refresh);
  const rows = me.passkeys.map(({ name, synced, inUse }) => [
    name,
    synced ? "copied to other devices by its provider" : "on one device only",
    inUse ? badge("in use now", "good") : null,
    button("Remove", remove(name), "danger"),
  ]);
  const name = field("Name of the device", { required: true });
  const form = element("form", { class: "fields" }, name.whole);
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    button("Invite", async () => {
      if (!form.reportValidity()) return;
      const order = { order: "invitePasskey", name: name.input.value.trim() };
      await give(order, "Add a passkey").then(refresh);
    }),
  );
  return section("Passkeys", table(["Name", "Stored", "", ""], rows, "None."), form);
}

function others(overview: Overview, refresh: () => void): HTMLElement {
  const remove = (account: string) => () =>
    give({ order: "removeAccount", account }, `Remove ${account}`).then(refresh);
  const rows = overview.server.accounts.map((account) => [
    account.name,
    account.roles.join(", ") || "none",
    account.name === overview.me.account
      ? "you"
      : button("Remove", remove(account.name), "danger"),
  ]);
  const name = field("Name", { required: true });
  const key = element("textarea", { rows: 5, required: true, spellcheck: "false" });
  const boxes = Object.keys(MEANING).map((role) => element("input", { type: "checkbox", value: role }));
  const form = element(
    "form",
    { class: "fields" },
    name.whole,
    element("label", { class: "all" }, element("span", {}, "Their public key"), key),
    element(
      "div",
      { class: "all" },
      ...boxes.map((box) => element("label", { class: "check" }, box, box.value)),
    ),
  );
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    button("Look at what will happen", async () => {
      if (!form.reportValidity()) return;
      const chosen = boxes.filter((box) => box.checked).map((box) => box.value);
      const account = name.input.value.trim();
      const order = { order: "addAccount", account, key: key.value, roles: chosen };
      await give(order, `Add ${account}`).then(refresh);
    }),
  );
  const hint = "They create their key with: qf account key <file>";
  return section(
    "Accounts",
    table(["Name", "Roles", ""], rows, "None."),
    element(
      "details",
      {},
      element("summary", {}, "Let another person sign in"),
      element("p", { class: "quiet" }, hint),
      form,
    ),
  );
}

/** The page. */
export function accountPage(overview: Overview, refresh: () => void, leave: () => void): Node[] {
  const { me } = overview;
  return [
    element("h1", {}, "Account"),
    facts([["Name", me.account], ["Session", `ends in ${me.minutesLeft} min at the latest`]]),
    element("div", { class: "buttons left" }, button("Sign out", leave, "plain")),
    roles(overview, refresh),
    passkeys(overview, refresh),
    others(overview, refresh),
  ];
}
