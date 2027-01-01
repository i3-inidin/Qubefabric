// The own account with its roles and passkeys, and those of others.

import { boxes } from "./choice.js";
import { externalSection } from "./external.js";
import { icon } from "./icons.js";
import { canTake, give, take } from "./orders.js";
import { area, badge, button, element, extra, facts, field, section, table } from "./page.js";
import { type Overview, text } from "./server.js";

const MEANING: Record<string, string> = {
  operation: "Start and stop Cubes, and look after the server",
  "forced-end": "End Cubes by force",
  commands: "Run commands in running Cubes",
  incidents: "Cut Cubes off if something is wrong with them",
  "image-trust": "Decide whose images are accepted",
  connections: "Decide who may reach whom",
  internet: "Decide what is open to and from the internet",
  keys: "Connect the server to a KMS, and export Cubes with their keys",
  "data-deletion": "Delete data for good, or replace it from a backup",
  logs: "Decide where logs lie, how long, and who else gets them",
  accounts: "Decide who may sign in, and how",
};

/** Ends a role before its time, or all of them. */
function endRole(role: string | null): Promise<string> {
  return text({ ask: "endRole", role });
}

/** Active roles in the head of every page. Nobody should forget what they may do. */
export function activeRoles({ me }: Overview, refresh: () => void): HTMLElement | null {
  const active = me.roles.filter(({ minutesLeft }) => minutesLeft !== null);
  if (active.length === 0) return null;
  const single = active.length === 1 ? active[0] : undefined;
  const label = single?.name ?? `${active.length} roles active`;
  const time = single ? ` · ${single.minutesLeft} min` : "";
  const title = `Active roles: ${label}${time}`;
  const rows = active.map(({ name, minutesLeft }) =>
    element(
      "li",
      {},
      element("span", {}, name, element("span", { class: "hint" }, `${minutesLeft} min left`)),
      button("End", () => endRole(name).then(refresh), "plain"),
    ),
  );
  return element(
    "details",
    { class: "roles" },
    element(
      "summary",
      { title, "aria-label": title, "data-count": active.length },
      element("span", {}, label),
      time && element("small", {}, time),
      icon("up"),
    ),
    element(
      "div",
      {},
      element("ul", {}, ...rows),
      button("End all", () => endRole(null).then(refresh)),
    ),
  );
}

function roles({ me }: Overview, refresh: () => void): HTMLElement {
  const minutes = field("Minutes", { type: "number", min: 1, max: 480, value: 60, required: true });
  const activate = (role: string) => async () => {
    if (!minutes.input.reportValidity()) return;
    await text({ ask: "activate", role, minutes: minutes.input.valueAsNumber });
    // Otherwise the page would not renew itself any more.
    minutes.input.defaultValue = minutes.input.value;
    refresh();
  };
  const rows = me.roles.map(({ name, minutesLeft }) => [
    name,
    MEANING[name] ?? "",
    minutesLeft === null ? null : badge(`active for ${minutesLeft} min`, "good"),
    minutesLeft === null
      ? button("Activate", activate(name), "plain")
      : button("End it", () => endRole(name).then(refresh), "plain"),
  ]);
  // A new version can bring a role that nobody holds yet.
  const open = Object.keys(MEANING).filter(canTake);
  const others = open.map((name) => [
    name,
    MEANING[name] ?? "",
    badge("not yours yet", ""),
    button("Take it", () => take(name).then(refresh), "plain"),
  ]);
  return section(
    "Roles",
    element("p", { class: "quiet" }, "Looking is always possible. Changes need an active role."),
    element("div", { class: "fields" }, minutes.whole),
    table(["Role", "Allows to", "", ""], [...rows, ...others], "You hold no role, so you can only look."),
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

function changeRoles(account: { name: string; roles: string[] }, refresh: () => void): void {
  const { whole, chosen } = boxes(MEANING, account.roles);
  const dialog = element("dialog", {}, element("h2", {}, `Roles of ${account.name}`), whole);
  const look = async () => {
    const roles = chosen();
    dialog.close();
    const order = { order: "setRoles", account: account.name, roles };
    await give(order, `Roles of ${account.name}`).then(refresh);
  };
  dialog.addEventListener("close", () => dialog.remove());
  dialog.append(
    element(
      "div",
      { class: "buttons" },
      button("Close", () => dialog.close(), "plain"),
      button("Look at what will happen", look),
    ),
  );
  document.body.append(dialog);
  dialog.showModal();
}

function personalKey({ me }: Overview, refresh: () => void): HTMLElement {
  const key = area("Public part of the new key", 5, "-----BEGIN …");
  return section(
    "Personal key",
    element("p", { class: "quiet" }, "For signing in on the command line. It withstands quantum computers."),
    facts([["In use", element("code", {}, me.key)]]),
    extra("Use another one", "Look at what will happen", [
      element("p", { class: "quiet all" }, "Create it with: qf account key <file>"),
      key.whole,
    ], () => give({ order: "replaceKey", key: key.input.value }, "Replace the personal key").then(refresh)),
  );
}

function others(overview: Overview, refresh: () => void): HTMLElement {
  const remove = (account: string) => () =>
    give({ order: "removeAccount", account }, `Remove ${account}`).then(refresh);
  const unlink = (account: string) => () =>
    give({ order: "unlink", account }, `Unlink ${account} from the identity service`).then(refresh);
  const rows = overview.server.accounts.map((account) => [
    account.name === overview.me.account ? `${account.name}, you` : account.name,
    account.roles.join(", ") || "none, can only look",
    account.groups ? `through ${account.groups.join(", ")}` : account.external ? "identity service as well" : "",
    element(
      "div",
      { class: "buttons left" },
      account.groups ? null : button("Change roles", () => changeRoles(account, refresh), "plain"),
      account.external && !account.groups ? button("Unlink", unlink(account.name), "plain") : null,
      account.name === overview.me.account
        ? null
        : button("Remove", remove(account.name), "danger"),
    ),
  ]);
  const name = field("Name", { required: true });
  const key = element("textarea", { rows: 5, required: true, spellcheck: "false" });
  const { whole: all, chosen } = boxes(MEANING, []);
  const form = element(
    "form",
    { class: "fields" },
    name.whole,
    element("label", { class: "all" }, element("span", {}, "Their public key"), key),
    all,
  );
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    button("Look at what will happen", async () => {
      if (!form.reportValidity()) return;
      const account = name.input.value.trim();
      const order = { order: "addAccount", account, key: key.value, roles: chosen() };
      await give(order, `Add ${account}`).then(refresh);
    }),
  );
  const hint = "They create their key with: qf account key <file>";
  return section(
    "Accounts",
    table(["Name", "Roles", "Signs in", ""], rows, "None."),
    element(
      "details",
      {},
      element("summary", {}, "Let another person sign in"),
      element("p", { class: "quiet" }, hint),
      form,
    ),
  );
}

/** One of its pages. */
export function accountPage(
  sub: string,
  overview: Overview,
  refresh: () => void,
  leave: () => void,
): Node[] {
  const { me } = overview;
  const parts: Record<string, () => HTMLElement[]> = {
    "sign-in": () => [passkeys(overview, refresh), personalKey(overview, refresh)],
    people: () => [others(overview, refresh)],
    service: () => [externalSection(overview, refresh, MEANING)],
  };
  const title = element("h1", {}, "Account");
  const part = parts[sub];
  if (part) return [title, ...part()];
  return [
    title,
    facts([["Name", me.account], ["Session", `ends in ${me.minutesLeft} min at the latest`]]),
    element("div", { class: "buttons left" }, button("Sign out", leave, "plain")),
    roles(overview, refresh),
  ];
}
