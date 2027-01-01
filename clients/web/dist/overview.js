// The first page: how the server and all Cubes are doing.
import { duration, short, size } from "./format.js";
import { findings } from "./care.js";
import { hostSummary } from "./host.js";
import { icon } from "./icons.js";
import { egressState } from "./egress.js";
import { badge, element, notice, tell } from "./page.js";
import { SignedOut, text } from "./server.js";
import { hints } from "./updates.js";
/** The quick view looks again after so many milliseconds. */
const PAUSE = 5000;
const TONES = {
    running: "good",
    starting: "busy",
    ending: "busy",
    waiting: "warn",
    planned: "",
    unclear: "bad",
    ended: "",
    new: "",
};
/** Text and tone for the list, the quick view and the full page. */
function statusOf(cube) {
    if (cube.quarantine) {
        const word = { limit: "limited", separate: "separated", isolate: "isolated" }[cube.quarantine.measure];
        return [word, "bad"];
    }
    if (cube.state === "running" && cube.health?.condition === "unhealthy")
        return ["unhealthy", "bad"];
    if (cube.state === "running" && cube.health?.condition === "starting")
        return ["getting ready", "busy"];
    if (cube.state === "planned" && cube.planned?.failed)
        return ["failed", "bad"];
    return [cube.state === "new" ? "never started" : cube.state, TONES[cube.state]];
}
export function state(cube) {
    const [label, tone] = statusOf(cube);
    const status = badge(label, tone);
    if (tone === "bad")
        status.prepend(icon("alert"));
    return status;
}
/** An issue in the current snapshot, not an alert delivery or a historical event. */
export const hasIssue = (cube) => statusOf(cube)[1] === "bad";
/** What kind of thing it is, in one word. */
export const kind = (cube) => (cube.machine ? "VM" : "Cube");
/** What else is to say about it, in one line. */
export function detail(cube) {
    if (cube.quarantine)
        return cube.quarantine.reason;
    if (cube.state === "running") {
        return `for ${duration(cube.seconds ?? 0)}`;
    }
    if (cube.state === "planned" && cube.planned) {
        const next = cube.planned.next ? `next run ${cube.planned.next}` : "no next run";
        return cube.detail ? `${next}, the latest: ${cube.detail}` : next;
    }
    return cube.waiting ?? cube.detail ?? "";
}
/** Warnings that concern the whole server. */
export function warnings({ server }) {
    const all = [];
    if (server.halted) {
        const text = "No Cube runs until this is solved. Then they start by themselves.";
        all.push(notice("bad", element("strong", {}, `Halted: ${server.halted}.`), ` ${text}`));
    }
    const { level, detail: room } = server.logs;
    if (level !== "fine") {
        const tone = level === "early" ? "warn" : "bad";
        const link = element("a", { href: "#logs/keeping" }, "Move the logs to another disk");
        all.push(notice(tone, `The disk with the logs fills up: ${room}. `, link, "."));
    }
    if (server.backup.warning) {
        const link = element("a", { href: "#backups" }, "Look at it");
        all.push(notice("warn", `Backups: ${server.backup.warning}. `, link, "."));
    }
    if (server.guard.secondsLeft !== null) {
        const link = element("a", { href: "#firewall" }, "Confirm that you still get in");
        all.push(notice("warn", "The firewall is only being tried. ", link, "."));
    }
    for (const { failure } of server.alerts.receivers) {
        if (!failure)
            continue;
        const link = element("a", { href: "#alerts/receivers" }, "Alerts");
        all.push(notice("warn", `An alert could not be sent: ${failure}. `, link, "."));
    }
    if (server.egress.problem) {
        const link = element("a", { href: "#egress/gateway" }, "Look at it");
        all.push(notice("bad", `${server.egress.problem}. `, link, "."));
    }
    for (const { name, daysLeft, automatic, trouble, problem } of server.sites) {
        if (problem) {
            const text = `${name} does not work: ${problem}. To try again, restart the Cube ingress.`;
            all.push(notice("bad", text));
            continue;
        }
        if (automatic) {
            const link = element("a", { href: "#ingress/websites" }, "Look at it");
            const text = `The certificate of ${name} could not be fetched: ${trouble}. `;
            if (trouble)
                all.push(notice(daysLeft === null ? "bad" : "warn", text, link, "."));
            continue;
        }
        if (daysLeft !== null && daysLeft > 14)
            continue;
        const when = (daysLeft ?? -1) < 0 ? "is missing or has expired" : `expires in ${daysLeft} days`;
        const link = element("a", { href: "#ingress/websites" }, "Replace it");
        all.push(notice("warn", `The certificate of ${name} ${when}. `, link, "."));
    }
    if (!server.protected) {
        const text = "No security chip is used. After a restored backup, removed accounts and keys are valid again.";
        all.push(notice("warn", text));
    }
    return all;
}
/** Only the running process has a current memory reading. */
function memory(cube) {
    const used = cube.usage?.memoryMib ?? cube.memoryMib;
    const limit = cube.memoryLimitMib;
    if (cube.state !== "running" || used == null) {
        return element("td", { class: "memory" }, cube.state === "running" ? "…" : "—");
    }
    const title = limit ? `${size(used)} of ${size(limit)}` : size(used);
    const bar = limit
        ? element("meter", { min: 0, max: limit, value: used, "aria-label": title })
        : null;
    return element("td", { class: "memory", title }, element("div", {}, bar, size(used)));
}
/** Explain the state without guessing at a cause when the check has no details. */
export function explanation(cube) {
    if (cube.quarantine)
        return ["Network restrictions", cube.quarantine.reason];
    if (cube.state === "running") {
        if (cube.health?.condition === "unhealthy")
            return ["Health check failed", cube.health.detail];
        if (cube.health?.condition === "starting")
            return ["Getting ready", cube.health.detail];
        if (cube.supervised === false)
            return ["Not supervised", "Stop this Cube and start it again."];
        const label = cube.label || (cube.image && short(cube.image));
        const machine = cube.machine;
        if (machine) {
            return ["Virtual machine", `${machine.processors} vCPUs · ${size(machine.memoryMib)} · ${machine.diskGib} GiB disk`];
        }
        return [cube.health ? "Health check passed" : "Running", cube.health?.detail || label || detail(cube)];
    }
    return [statusOf(cube)[0], detail(cube)];
}
/** Short, read-only extract. Read it only while visible, at the overview's usual refresh rate. */
function quickView(cube, previous) {
    const [title, why] = explanation(cube);
    const panel = element("div", { class: "quick-view" });
    const more = element("a", { href: `#cube/${cube.name}`, class: "more" }, "Details", icon("arrow"));
    const show = element("button", { type: "button", class: "plain show-output" });
    const toggle = (open) => {
        panel.querySelector(".quick-output")?.remove();
        show.replaceChildren(icon("terminal"), open ? "Hide output" : "View output");
        show.setAttribute("aria-expanded", String(open));
        if (!open)
            return;
        const words = element("pre", {
            class: "quick-output", tabindex: 0, "data-own": true, "aria-label": `Latest output of ${cube.name}`,
        }, previous || "Reading …");
        previous = undefined;
        panel.append(words);
        requestAnimationFrame(async () => {
            try {
                while (words.isConnected) {
                    const content = await text({ ask: "output", cube: cube.name, last: 8, find: "" });
                    const next = content || "It has not written anything yet.";
                    if (words.textContent !== next && getSelection()?.isCollapsed)
                        words.textContent = next;
                    await new Promise((done) => setTimeout(done, PAUSE));
                }
            }
            catch (error) {
                if (!words.isConnected)
                    return;
                if (error instanceof SignedOut)
                    return tell(error);
                words.textContent = error instanceof Error ? error.message : String(error);
            }
        });
    };
    show.addEventListener("click", () => toggle(show.getAttribute("aria-expanded") !== "true"));
    panel.append(element("div", { class: "explanation" }, element("strong", {}, title), why ? element("p", {}, why) : null), element("div", { class: "quick-actions" }, cube.state === "new" ? null : show, more));
    toggle(previous !== undefined && cube.state !== "new");
    return panel;
}
/** One expanded row at a time. Unlike a form, an open row can be refreshed safely. */
function cubeList(cubes) {
    if (!cubes.length) {
        return element("div", { class: "empty-list" }, icon("Cubes"), "No Cube has been started here yet.");
    }
    const before = document.querySelector(".cube-list");
    const open = before?.querySelector(".cube-row.expanded");
    const selected = before ? open?.dataset.name : cubes.find(hasIssue)?.name;
    const previous = open?.querySelector(".quick-output")?.textContent ?? undefined;
    const labels = ["Name", "Type", "State", "CPU", "Memory", "Uptime", ""];
    const table = element("table", { "aria-label": "Cubes and virtual machines" }, element("thead", {}, element("tr", {}, ...labels.map((label) => element("th", { scope: "col" }, label)))));
    let close;
    for (const [index, cube] of cubes.entries()) {
        const { name, seconds } = cube;
        const running = cube.state === "running";
        const cpu = running ? (cube.usage ? `${cube.usage.cpuPercent}%` : "…") : "—";
        const uptime = running && seconds != null ? duration(seconds).replace(/ (d|h|min|s)/g, "$1") : "—";
        const link = element("a", { href: `#cube/${name}`, class: "name" }, icon(cube.machine ? "vm" : "cube"), name);
        const id = `cube-detail-${index}`;
        const toggle = element("button", {
            type: "button", class: "cube-toggle", "aria-label": `Quick view of ${name}`,
            "aria-controls": id, "aria-expanded": "false",
        }, icon("right"));
        const row = element("tr", { class: "cube-summary" }, element("td", { "data-type": kind(cube) }, link), element("td", {}, kind(cube)), element("td", {}, state(cube)), element("td", {}, cpu), memory(cube), element("td", {}, uptime), element("td", {}, toggle));
        const cell = element("td", { colspan: labels.length });
        const details = element("tr", { id, class: "cube-detail", hidden: true }, cell);
        const group = element("tbody", { class: "cube-row", "data-name": name }, row, details);
        const collapse = () => {
            group.classList.remove("expanded");
            toggle.setAttribute("aria-expanded", "false");
            details.hidden = true;
            cell.replaceChildren();
            close = undefined;
        };
        const expand = (output) => {
            close?.();
            group.classList.add("expanded");
            toggle.setAttribute("aria-expanded", "true");
            details.hidden = false;
            cell.append(quickView(cube, output));
            close = collapse;
        };
        row.addEventListener("click", (event) => {
            if (event.target instanceof Element && event.target.closest("a"))
                return;
            if (details.hidden)
                expand();
            else
                collapse();
        });
        group.addEventListener("keydown", (event) => {
            if (event.key === "Escape" && !details.hidden) {
                collapse();
                toggle.focus();
            }
        });
        if (selected === name)
            expand(previous);
        table.append(group);
    }
    return element("div", { class: "cube-list" }, table);
}
/** Shared gateways stay visible even when there are no user Cubes. */
function gateways({ server }) {
    const ingress = server.cubes.find((cube) => cube.name === "ingress" && cube.state !== "new");
    const gateway = (name, status) => element("a", { href: `#${name.toLowerCase()}` }, name, status);
    return element("div", { class: "gateways", role: "group", "aria-label": "Ways in and out" }, gateway("Ingress", ingress ? state(ingress) : badge("not set up", "")), gateway("Egress", egressState(server.egress)));
}
/** The complete answer about the server, for those who want to know everything. */
function complete() {
    const words = element("pre", { class: "output", tabindex: 0 }, "Reading …");
    const whole = element("details", {}, element("summary", {}, "Everything about this server"), words);
    whole.addEventListener("toggle", () => {
        if (!whole.open)
            return;
        text({ ask: "server" })
            .then((said) => {
            words.textContent = said;
        })
            .catch(tell);
    });
    return whole;
}
/** The page. */
export function overviewPage(overview) {
    const cubes = overview.server.cubes
        .filter(({ name }) => name !== "ingress")
        .sort((one, other) => one.name.localeCompare(other.name));
    return [
        element("div", { class: "title overview-title" }, element("h1", {}, "Cubes", element("span", { class: "cube-count" }, String(cubes.length))), element("a", { href: "#create", class: "button" }, icon("plus"), "New Cube")),
        ...warnings(overview),
        ...hints(overview),
        ...findings(overview),
        hostSummary(overview),
        cubeList(cubes),
        gateways(overview),
        complete(),
    ];
}
