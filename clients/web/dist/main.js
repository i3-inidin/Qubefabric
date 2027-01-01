// Decides which page is shown.
import { accountPage, activeRoles } from "./account.js";
import { alertsPage } from "./alerts.js";
import { assistantPage } from "./assistant.js";
import { auditPage } from "./audit.js";
import { backupsPage } from "./backups.js";
import { connectionsPage } from "./connections.js";
import { formPage } from "./create.js";
import { cubePage } from "./cube.js";
import { adaptPage, dockerPage, dockerSection, programs } from "./docker.js";
import { egressPage } from "./egress.js";
import { firewallPage } from "./firewall.js";
import { forget, invitationPage, restore, signInPage } from "./enter.js";
import { imagesPage } from "./images.js";
import { ingressPage } from "./ingress.js";
import { overviewPage } from "./overview.js";
import { button, element, informWith, notice, tell } from "./page.js";
import { confirmWith, data, SignedOut, text } from "./server.js";
import { screenPage } from "./screen.js";
import { storagePage } from "./storage.js";
import { template, templatesPage } from "./templates.js";
import { updatesPage } from "./updates.js";
import { BACK, handBack } from "./voucher.js";
const PAGES = [
    ["", "Cubes"],
    ["connections", "Connections"],
    ["ingress", "Ingress"],
    ["egress", "Egress"],
    ["images", "Images"],
    ["storage", "Storage"],
    ["backups", "Backups"],
    ["alerts", "Alerts"],
    ["updates", "Updates"],
    ["firewall", "Firewall"],
    ["assistant", "Assistant"],
    ["audit", "Audit"],
];
/** Pages look again by themselves after so many milliseconds. */
const INTERVAL = 5000;
/** Except for this one, and while somebody describes a Cube. */
const CALM = ["audit", "screen"];
let shown = 0;
let earlier = "";
/** Somebody has chosen something on this page. */
let touched = false;
/** How often somebody has entered something on a page. */
let entries = 0;
function place() {
    return decodeURIComponent(location.hash.slice(1)).split("/");
}
function enter(reason = "") {
    shown += 1;
    document.body.replaceChildren(signInPage(() => void show(), reason));
}
async function leave() {
    await text({ ask: "signOut" }).catch(() => undefined);
    await forget();
    enter();
}
function frame(page, overview, content) {
    const here = ["cube", "create", "change", "template", "docker", "adapt", "screen"].includes(page) ? "" : page;
    const links = PAGES.map(([target, label]) => element("a", { href: `#${target}`, ...(target === here ? { "aria-current": "page" } : {}) }, label));
    touched = false;
    const parts = [
        element("header", {}, element("a", { href: "#", class: "brand" }, element("img", { src: "/icon.svg", alt: "" }), "Qubefabric"), element("nav", { "aria-label": "Pages" }, ...links), overview ? activeRoles(overview, () => void show()) : null, element("a", {
            href: "#account",
            class: "me",
            title: "Your account",
            ...(page === "account" ? { "aria-current": "page" } : {}),
        }, overview?.me.account)),
        element("main", {}, ...content),
        element("footer", { class: "quiet" }, "Prototype, not released for operation."),
    ];
    // Somebody may have begun the next order before the page has caught up.
    const dialog = earlier === location.hash ? document.querySelector("dialog") : null;
    if (!dialog) {
        document.body.replaceChildren(...parts);
        return;
    }
    for (const old of [...document.body.children])
        if (old !== dialog)
            old.remove();
    dialog.before(...parts);
}
async function content(page, detail, overview) {
    // If an order came to nothing, what was entered for it stays.
    const refresh = (answer) => void show(answer !== null);
    const done = (cube) => {
        location.hash = cube === "ingress" ? cube : `cube/${cube}`;
    };
    switch (page) {
        case "":
            return overviewPage(overview);
        case "cube":
            return cubePage(detail, overview, refresh);
        case "screen":
            return screenPage(detail, overview, refresh);
        case "create":
            if (!detail)
                return templatesPage(overview, dockerSection(overview), programs(overview));
            return formPage(detail === "own" ? {} : { image: detail }, overview, done, refresh);
        case "change":
            return formPage({ cube: detail }, overview, done, refresh);
        case "template": {
            const chosen = template(detail);
            if (!chosen)
                return [notice("warn", "There is no such template.")];
            return formPage({ template: chosen }, overview, done, refresh);
        }
        case "docker":
            return dockerPage(detail, overview, done, refresh);
        case "adapt":
            return adaptPage(detail, overview, done, refresh);
        case "images":
            return imagesPage(overview, refresh);
        case "connections":
            return connectionsPage(overview, refresh);
        case "ingress":
            return ingressPage(overview, refresh);
        case "egress":
            return egressPage(overview, refresh);
        case "storage":
            return storagePage(overview, refresh);
        case "backups":
            return backupsPage(overview, refresh);
        case "alerts":
            return alertsPage(overview, refresh);
        case "updates":
            return updatesPage(overview, refresh);
        case "firewall":
            return firewallPage(overview, refresh);
        case "assistant":
            return assistantPage(overview, refresh);
        case "audit":
            return auditPage();
        case "account":
            return accountPage(overview, refresh, leave);
        default:
            return [notice("warn", "There is no such page.")];
    }
}
/** The parts that somebody has opened, by their names. */
const unfolded = () => [...document.querySelectorAll("details[open] > summary")].map((one) => one.innerText);
/** Renews the page. By itself, it does so only if nobody would lose anything. */
async function show(asked = true) {
    shown += 1;
    const mine = shown;
    const before = unfolded();
    const entered = entries;
    const [page = "", ...rest] = place();
    // The name of an image contains slashes.
    const detail = rest.join("/");
    try {
        const overview = await data({ ask: "overview" });
        confirmWith(overview);
        // Somebody may have gone on to another page in the meantime.
        if (mine !== shown)
            return;
        const parts = await content(page, detail, overview);
        if (mine !== shown)
            return;
        // Somebody may have begun to type in the meantime.
        const same = earlier === location.hash;
        if (same && (entries !== entered || (!asked && busy()))) {
            setTimeout(() => void again(mine), INTERVAL);
            return;
        }
        // What somebody has opened since then stays open.
        const since = unfolded().filter((name) => !before.includes(name));
        frame(page, overview, parts);
        for (const one of document.querySelectorAll("details > summary")) {
            if (since.includes(one.innerText))
                one.parentElement?.setAttribute("open", "");
        }
        if (earlier !== location.hash)
            scrollTo(0, 0);
        earlier = location.hash;
        if (!CALM.includes(page) && !document.querySelector("form.calm"))
            setTimeout(() => void again(mine), INTERVAL);
    }
    catch (error) {
        if (mine !== shown)
            return;
        if (error instanceof SignedOut)
            return tell(error);
        const words = error instanceof Error ? error.message : String(error);
        frame(page, null, [notice("bad", words), button("Try again", () => show())]);
    }
}
/** Whether somebody is doing something that a new page would undo. */
function busy() {
    if (touched || document.hidden || document.querySelector("dialog, details[open], figure:hover"))
        return true;
    const here = document.activeElement;
    if (here?.matches("input, textarea, select, pre, svg") || !getSelection()?.isCollapsed)
        return true;
    const texts = [...document.querySelectorAll("input, textarea")];
    // The value of a box never changes, and never equals its default.
    return texts.some((one) => one.type === "checkbox"
        ? one.checked !== one.defaultChecked
        : one.value !== one.defaultValue);
}
async function again(mine) {
    if (mine !== shown)
        return;
    if (busy()) {
        setTimeout(() => void again(mine), INTERVAL);
        return;
    }
    // Whoever uses the keyboard stays where they were.
    const places = () => [...document.querySelectorAll("a, button, summary")];
    const before = places();
    const place = before.findIndex((one) => one === document.activeElement);
    await show(false);
    const after = places();
    if (place >= 0 && after.length === before.length)
        after[place]?.focus();
}
informWith((error) => {
    if (error instanceof SignedOut) {
        void forget();
        enter("Your session has ended.");
        return;
    }
    const words = error instanceof Error ? error.message : String(error);
    const message = notice("bad toast", element("pre", {}, words));
    message.append(button("Close", () => message.remove(), "plain"));
    document.querySelector(".toast")?.remove();
    document.body.append(message);
});
document.addEventListener("change", () => {
    touched = true;
});
// Before the fields hear of it themselves, because some of them ask for a new page.
for (const kind of ["input", "change"]) {
    const count = ({ target }) => {
        if (target instanceof Element && !target.closest("dialog"))
            entries += 1;
    };
    document.addEventListener(kind, count, true);
}
async function start() {
    if (location.pathname === BACK) {
        document.body.replaceChildren(handBack());
        return;
    }
    const code = location.hash.match(/^#invite=([0-9a-z]+)$/i)?.[1];
    if (code) {
        // The code does not stay in the address or in the history.
        history.replaceState(null, "", "/");
        shown += 1;
        document.body.replaceChildren(await invitationPage(code, () => enter()));
    }
    else if (await restore()) {
        await show();
    }
    else {
        enter();
    }
}
addEventListener("hashchange", () => {
    if (location.hash.startsWith("#invite="))
        start().catch(tell);
    else if (document.querySelector("header"))
        void show();
});
start().catch(tell);
