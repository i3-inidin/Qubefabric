// Decides which page is shown.
import { accountPage } from "./account.js";
import { alertsPage } from "./alerts.js";
import { assistantPage } from "./assistant.js";
import { logsPage } from "./audit.js";
import { backupsPage } from "./backups.js";
import { connectionsPage } from "./connections.js";
import { formPage } from "./create.js";
import { cubePage } from "./cube.js";
import { adaptPage, beginPage, dockerPage } from "./docker.js";
import { egressPage } from "./egress.js";
import { firewallPage } from "./firewall.js";
import { forget, invitationPage, restore, signInPage } from "./enter.js";
import { imagesPage } from "./images.js";
import { ingressPage } from "./ingress.js";
import { icon } from "./icons.js";
import { menuOf, row } from "./menus.js";
import { navigation } from "./navigation.js";
import { rolesFrom } from "./orders.js";
import { overviewPage } from "./overview.js";
import { button, element, informWith, notice, tell } from "./page.js";
import { settled } from "./pending.js";
import { keepPictures, renew, substance, untouched } from "./renew.js";
import { confirmWith, data, SignedOut, text } from "./server.js";
import { screenPage } from "./screen.js";
import { storagePage } from "./storage.js";
import { template } from "./templates.js";
import { updatesPage } from "./updates.js";
import { usersPage } from "./users.js";
import { BACK, handBack } from "./voucher.js";
/** Pages look again by themselves after so many milliseconds. */
const INTERVAL = 5000;
/** Except for these and a screen, and while somebody describes a Cube. */
const CALM = ["logs", "logs/orders"];
/** Their submenu is not part of the sidebar. */
const APART = ["create", "account"];
let shown = 0;
let earlier = "";
/** Somebody has chosen something on this page. */
let touched = false;
/** A button of the mouse is down, or a finger. */
let pressed = false;
/** How often somebody has pressed something, with the mouse or a key. */
let clicks = 0;
/** What the page depends on that is shown, and what its sidebar does. */
let before = { all: "", roles: "" };
/** How often somebody has entered something on a page. */
let entries = 0;
function place() {
    return decodeURIComponent(location.hash.slice(1)).split("/");
}
function enter(reason = "") {
    shown += 1;
    document.body.classList.remove("console");
    document.body.replaceChildren(signInPage(() => void show(), reason));
}
async function leave() {
    await text({ ask: "signOut" }).catch(() => undefined);
    await forget();
    enter();
}
/** The page above this one. */
function above(page, [name = ""]) {
    const link = (place, label) => element("a", { class: "back-link", href: `#${place}` }, icon("back"), label);
    if (page === "change" || page === "screen")
        return link(`cube/${name}`, name);
    if (["template", "docker", "adapt"].includes(page))
        return link("create", "New Cube");
    if (page === "create" && !menuOf(page, null).some(([place]) => place === name)) {
        return link("create/image", "New Cube");
    }
    return page === "cube" || page === "create" ? link("", "Cubes") : null;
}
/** Shows the page. If somebody is looking at it already, as little as possible changes. */
function frame(page, rest, overview, content, looking = false) {
    document.body.classList.add("console");
    const sub = rest.join("/");
    const menu = menuOf(page, overview);
    const [title = "", ...others] = content;
    const tabs = menu.some(([place]) => place === sub)
        ? row(page, sub, menu, APART.includes(page) ? "" : "narrow")
        : null;
    const sidebar = navigation(page, sub, overview, () => void show(), leave);
    const all = [above(page, rest), title, tabs, ...others];
    const inside = all.filter((one) => one instanceof Node);
    untouched(inside);
    const roles = overview?.me.roles.map(({ name, minutesLeft }) => (minutesLeft === null ? "" : name));
    const now = { all: overview ? substance(overview) : "", roles: String(roles) };
    const last = before;
    before = now;
    const [header, main] = [document.querySelector("header"), document.querySelector("main")];
    if (looking && header && main && now.roles === last.roles && renew([header], [sidebar])) {
        if (now.all !== last.all || !renew([...main.childNodes], inside))
            main.replaceChildren(...inside);
        return;
    }
    touched = false;
    keepPictures(sidebar);
    const parts = [
        sidebar,
        element("main", { "data-page": page || "overview" }, ...inside),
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
async function content(page, rest, overview) {
    // The name of an image contains slashes.
    const detail = rest.join("/");
    const menu = menuOf(page, overview);
    const known = menu.some(([place]) => place === detail);
    if (menu.length && !known && page !== "create") {
        return [notice("warn", "There is no such page.")];
    }
    // If an order came to nothing, what was entered for it stays.
    const refresh = (answer) => void show(answer !== null);
    const done = (cube) => {
        location.hash = cube === "ingress" ? cube : `cube/${cube}`;
    };
    switch (page) {
        case "":
            return overviewPage(overview);
        case "cube":
            return cubePage(rest[0] ?? "", rest[1] ?? "", overview, refresh);
        case "screen":
            return screenPage(detail, overview, refresh);
        case "create":
            if (known)
                return beginPage(detail, overview);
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
            return imagesPage(detail, overview, refresh);
        case "connections":
            return connectionsPage(detail, overview, refresh);
        case "ingress":
            return ingressPage(detail, overview, refresh);
        case "egress":
            return egressPage(detail, overview, refresh);
        case "storage":
            return storagePage(detail, overview, refresh);
        case "backups":
            return backupsPage(detail, overview, refresh);
        case "alerts":
            return alertsPage(detail, overview, refresh);
        case "updates":
            return updatesPage(detail, overview, refresh);
        case "firewall":
            return firewallPage(detail, overview, refresh);
        case "assistant":
            return assistantPage(detail, overview, refresh);
        case "logs":
            return logsPage(detail, overview, refresh);
        case "users":
            return usersPage(detail, overview, refresh);
        case "account":
            return accountPage(detail, overview, refresh, leave);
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
    const open = unfolded();
    const entered = entries;
    const clicked = clicks;
    const [page = "", ...rest] = place();
    try {
        const overview = await data({ ask: "overview" });
        confirmWith(overview);
        rolesFrom(overview);
        // Somebody may have gone on to another page in the meantime.
        if (mine !== shown)
            return;
        const parts = await content(page, rest, overview);
        // Whoever is looking at the page should not see how its parts are being filled.
        if (!asked && earlier === location.hash)
            await settled();
        if (mine !== shown)
            return;
        // Somebody may have begun to type in the meantime.
        const same = earlier === location.hash;
        if (same && (entries !== entered || (!asked && (clicks !== clicked || busy())))) {
            setTimeout(() => void again(mine), INTERVAL);
            return;
        }
        // What somebody has opened since then stays open.
        const since = unfolded().filter((name) => !open.includes(name));
        frame(page, rest, overview, parts, same && !asked);
        for (const one of document.querySelectorAll("details > summary")) {
            if (since.includes(one.innerText))
                one.parentElement?.setAttribute("open", "");
        }
        if (earlier !== location.hash)
            scrollTo(0, 0);
        earlier = location.hash;
        const calm = CALM.includes([page, ...rest].join("/")) || page === "screen";
        if (!calm && !document.querySelector("form.calm"))
            setTimeout(() => void again(mine), INTERVAL);
    }
    catch (error) {
        if (mine !== shown)
            return;
        if (error instanceof SignedOut)
            return tell(error);
        const words = error instanceof Error ? error.message : String(error);
        frame(page, rest, null, [notice("bad", words), button("Try again", () => show())]);
    }
}
/** Whether somebody is doing something that a new page would undo. */
function busy() {
    if (touched || pressed || document.hidden || document.querySelector('dialog, details[open], figure:hover, .menu-toggle[aria-expanded="true"]'))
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
    const earlier = places();
    const here = document.activeElement;
    const place = earlier.findIndex((one) => one === here);
    await show(false);
    const after = places();
    if (place >= 0 && !here?.isConnected && after.length === earlier.length)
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
document.addEventListener("click", () => {
    clicks += 1;
});
// A button that is being pressed must not be replaced before it is let go.
document.addEventListener("pointerdown", () => {
    pressed = true;
});
for (const kind of ["pointerup", "pointercancel"]) {
    document.addEventListener(kind, () => setTimeout(() => {
        pressed = false;
    }));
}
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
        document.body.classList.remove("console");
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
