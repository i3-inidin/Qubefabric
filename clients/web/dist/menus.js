// The sub pages of every page, and the submenus and rows of links that lead to them.
import { element } from "./page.js";
/** The first sub page opens together with the page itself. */
const MENUS = {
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
export function menuOf(page, overview) {
    const all = MENUS[page] ?? [];
    const without = (...places) => all.filter(([place]) => !places.includes(place));
    if (page === "ingress") {
        const cube = overview?.server.cubes.find(({ name }) => name === "ingress");
        if (cube && cube.state !== "new")
            return all;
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
export function links(page, here, entries) {
    return entries.map(([place, label]) => element("a", {
        href: `#${page}${place && `/${place}`}`,
        ...(place === here ? { "aria-current": "page" } : {}),
    }, label));
}
/** The links in a row above the content. */
export function row(page, here, entries, look = "") {
    return element("nav", { class: `tabs ${look}`, "aria-label": "Sub pages" }, ...links(page, here, entries));
}
