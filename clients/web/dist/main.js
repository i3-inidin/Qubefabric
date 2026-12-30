// Decides which page is shown.
import { accountPage } from "./account.js";
import { auditPage } from "./audit.js";
import { connectionsPage } from "./connections.js";
import { createPage } from "./create.js";
import { cubePage } from "./cube.js";
import { forget, invitationPage, restore, signInPage } from "./enter.js";
import { internetPage } from "./internet.js";
import { overviewPage } from "./overview.js";
import { button, element, informWith, notice, tell } from "./page.js";
import { data, SignedOut, text } from "./server.js";
import { storagePage } from "./storage.js";
import { updatePage, updatesPage } from "./updates.js";
const PAGES = [
    ["", "Cubes"],
    ["connections", "Connections"],
    ["internet", "Internet"],
    ["storage", "Storage and keys"],
    ["updates", "Updates"],
    ["audit", "Audit"],
    ["account", "Account"],
];
/** The first page looks again by itself after so many milliseconds. */
const INTERVAL = 5000;
let shown = 0;
let earlier = "";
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
function frame(page, account, content) {
    const here = ["cube", "create", "update"].includes(page) ? "" : page;
    const links = PAGES.map(([target, label]) => element("a", { href: `#${target}`, ...(target === here ? { "aria-current": "page" } : {}) }, label));
    const parts = [
        element("header", {}, element("a", { href: "#", class: "brand" }, element("img", { src: "/icon.svg", alt: "" }), "Qubefabric"), element("nav", { "aria-label": "Pages" }, ...links), element("span", { class: "quiet" }, account)),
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
    const refresh = () => void show();
    switch (page) {
        case "":
            return overviewPage(overview);
        case "cube":
            return cubePage(detail, overview, refresh);
        case "create":
            return createPage(detail, (cube) => {
                location.hash = `cube/${cube}`;
            });
        case "connections":
            return connectionsPage(overview, refresh);
        case "internet":
            return internetPage(overview, refresh);
        case "storage":
            return storagePage(overview, refresh);
        case "updates":
            return updatesPage(overview, refresh);
        case "update":
            return updatePage(detail, () => {
                location.hash = `cube/${detail}`;
            });
        case "audit":
            return auditPage();
        case "account":
            return accountPage(overview, refresh, leave);
        default:
            return [notice("warn", "There is no such page.")];
    }
}
async function show() {
    shown += 1;
    const mine = shown;
    const [page = "", detail = ""] = place();
    try {
        const overview = await data({ ask: "overview" });
        // Somebody may have gone on to another page in the meantime.
        if (mine !== shown)
            return;
        const parts = await content(page, detail, overview);
        if (mine !== shown)
            return;
        frame(page, overview.me.account, parts);
        if (earlier !== location.hash)
            scrollTo(0, 0);
        earlier = location.hash;
        if (page === "")
            setTimeout(() => void again(mine), INTERVAL);
    }
    catch (error) {
        if (mine !== shown)
            return;
        if (error instanceof SignedOut)
            return tell(error);
        const words = error instanceof Error ? error.message : String(error);
        frame(page, "", [notice("bad", words), button("Try again", () => show())]);
    }
}
async function again(mine) {
    if (mine !== shown)
        return;
    if (document.hidden || document.querySelector("dialog")) {
        setTimeout(() => void again(mine), INTERVAL);
        return;
    }
    await show();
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
async function start() {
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
