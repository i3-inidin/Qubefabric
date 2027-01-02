// Everybody who may sign in, what they may do, and the service that vouches for them.

import { boxes } from "./choice.js";
import { externalSection } from "./external.js";
import { canTake, give, take } from "./orders.js";
import { badge, button, element, field, section, table } from "./page.js";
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
export function endRole(role: string | null): Promise<string> {
  return text({ ask: "endRole", role });
}

function roles({ me, server }: Overview, refresh: () => void): HTMLElement {
  const minutes = field("Minutes", { type: "number", min: 1, max: 480, value: 60, required: true });
  const activate = (role: string) => async () => {
    if (!minutes.input.reportValidity()) return;
    await text({ ask: "activate", role, minutes: minutes.input.valueAsNumber });
    // Otherwise the page would not renew itself any more.
    minutes.input.defaultValue = minutes.input.value;
    refresh();
  };
  const holders = (role: string) =>
    server.accounts.filter(({ roles }) => roles.includes(role)).map(({ name }) => name);
  const rows = Object.entries(MEANING).map(([name, meaning]) => {
    const mine = me.roles.find((role) => role.name === name);
    const parts = (state: HTMLElement | null, work: HTMLElement | null) => [
      name,
      meaning,
      holders(name).join(", ") || "nobody",
      state,
      work,
    ];
    if (!mine) {
      // A new version can bring a role that nobody holds yet.
      const mayTake = canTake(name) && button("Take it", () => take(name).then(refresh), "plain");
      return parts(badge("not yours", ""), mayTake || null);
    }
    return mine.minutesLeft === null
      ? parts(null, button("Activate", activate(name), "plain"))
      : parts(
          badge(`active for ${mine.minutesLeft} min`, "good"),
          button("End it", () => endRole(name).then(refresh), "plain"),
        );
  });
  return section(
    "Roles",
    element(
      "p",
      { class: "quiet" },
      "Looking is always possible. Changes need an active role. Who holds which one is decided under ",
      element("a", { href: "#users" }, "People"),
      ".",
    ),
    element("div", { class: "fields" }, minutes.whole),
    table(["Role", "Allows to", "Held by", "", ""], rows, ""),
  );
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

function others(overview: Overview, refresh: () => void): HTMLElement {
  const remove = (account: string) => () =>
    give({ order: "removeAccount", account }, `Remove ${account}`).then(refresh);
  const unlink = (account: string) => () =>
    give({ order: "unlink", account }, `Unlink ${account} from the identity service`).then(refresh);
  const rows = overview.server.accounts.map((account) => [
    account.name === overview.me.account ? `${account.name}, you` : account.name,
    account.roles.join(", ") || "none, can only look",
    account.groups ? `through ${account.groups.join(", ")}` : account.external ? "identity service as well" : "passkey or personal key",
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
    "People",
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
export function usersPage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const title = element("h1", {}, "User management");
  if (sub === "roles") return [title, roles(overview, refresh)];
  if (sub === "service") return [title, externalSection(overview, refresh, MEANING)];
  return [title, others(overview, refresh)];
}
