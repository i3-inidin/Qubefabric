// The own account: who is signed in here, and how.

import { give } from "./orders.js";
import { area, badge, button, element, extra, facts, field, section, table } from "./page.js";
import type { Overview } from "./server.js";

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

/** One of its pages. */
export function accountPage(
  sub: string,
  overview: Overview,
  refresh: () => void,
  leave: () => void,
): Node[] {
  const { me } = overview;
  const title = element("h1", {}, "Account");
  if (sub === "sign-in") return [title, passkeys(overview, refresh), personalKey(overview, refresh)];
  const active = me.roles.filter(({ minutesLeft }) => minutesLeft !== null).map(({ name }) => name);
  return [
    title,
    facts([
      ["Name", me.account],
      ["Session", `ends in ${me.minutesLeft} min at the latest`],
      ["Your roles", me.roles.map(({ name }) => name).join(", ") || "none, so you can only look"],
      ["Active now", active.join(", ") || "none"],
    ]),
    element(
      "div",
      { class: "buttons left" },
      element("a", { class: "button plain", href: "#users/roles" }, "Activate roles"),
      button("Sign out", leave, "plain"),
    ),
  ];
}
