// The sub pages of every page, and the submenus and rows of links that lead to them.

import { element } from "./page.js";
import type { Overview } from "./server.js";

/** Where a sub page lies below its page, and how it is called. */
export type Entry = [place: string, label: string];

/** The first sub page opens together with the page itself. */
const MENUS: Record<string, Entry[]> = {
  create: [
    ["", "Templates"],
    ["docker", "Docker"],
    ["file", "Compose or Kubernetes"],
    ["image", "Image of your own"],
  ],
  images: [
    ["", "On this server"],
    ["fetch", "Fetch an image"],
    ["checks", "Daily checks"],
    ["keys", "Trusted keys"],
  ],
  storage: [
    ["", "Partitions"],
    ["disks", "Disks"],
    ["use", "What goes where"],
    ["volumes", "Volumes"],
    ["secrets", "Secrets"],
    ["kms", "Key management"],
    ["folder", "Backup folder"],
  ],
  backups: [
    ["", "Schedule"],
    ["restore", "Restore"],
    ["transfer", "Export and import"],
  ],
  connections: [
    ["", "Allowed"],
    ["events", "What happened"],
  ],
  ingress: [
    ["", "State"],
    ["websites", "Websites"],
    ["ports", "Open ports"],
    ["address", "This interface"],
    ["usage", "Usage"],
    ["visits", "Visits"],
  ],
  egress: [
    ["", "Permissions"],
    ["gateway", "Gateway"],
    ["usage", "Usage"],
    ["events", "What happened"],
  ],
  firewall: [
    ["", "Access"],
    ["strict", "Stricter settings"],
  ],
  alerts: [
    ["", "Current issues"],
    ["receivers", "Receivers"],
    ["limits", "Limits"],
  ],
  updates: [
    ["", "Under way"],
    ["software", "Qubefabric"],
    ["packages", "Packages"],
    ["daily", "Daily check"],
    ["maintenance", "Maintenance"],
  ],
  logs: [
    ["", "Audit"],
    ["orders", "Orders"],
    ["keeping", "Folder and time"],
    ["forwarding", "Forwarding"],
  ],
  assistant: [
    ["", "Questions"],
    ["model", "Language model"],
  ],
  users: [
    ["", "People"],
    ["roles", "Roles"],
    ["service", "Identity service"],
  ],
  account: [
    ["", "You"],
    ["sign-in", "Sign-in"],
  ],
};

/** The sub pages that make sense at the moment. */
export function menuOf(page: string, overview: Overview | null): Entry[] {
  const all = MENUS[page] ?? [];
  const without = (...places: string[]) => all.filter(([place]) => !places.includes(place));
  if (page === "ingress") {
    const cube = overview?.server.cubes.find(({ name }) => name === "ingress");
    if (cube && cube.state !== "new") return all;
    return [["", "Set up"], ...without("", "usage", "visits")];
  }
  if (page === "account") {
    // Whoever gets in through a group only does so as long as they belong to it.
    const mine = overview?.server.accounts.find(({ name }) => name === overview.me.account);
    return mine?.groups ? without("sign-in") : all;
  }
  return all;
}

/** A link to each of them. */
export function links(page: string, here: string, entries: Entry[]): HTMLElement[] {
  return entries.map(([place, label]) =>
    element(
      "a",
      {
        href: `#${page}${place && `/${place}`}`,
        ...(place === here ? { "aria-current": "page" } : {}),
      },
      label,
    ),
  );
}

/** The links in a row above the content. */
export function row(page: string, here: string, entries: Entry[], look = ""): HTMLElement {
  return element(
    "nav",
    { class: `tabs ${look}`, "aria-label": "Sub pages" },
    ...links(page, here, entries),
  );
}
