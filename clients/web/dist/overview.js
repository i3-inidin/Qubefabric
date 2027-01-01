// The first page: how the server and all Cubes are doing.
import { duration, size } from "./format.js";
import { findings } from "./care.js";
import { course } from "./chart.js";
import { egressState } from "./egress.js";
import { badge, element, notice, section, table, tell } from "./page.js";
import { text } from "./server.js";
import { hints } from "./updates.js";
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
/** The state of a Cube in one word. */
export function state(cube) {
    if (cube.quarantine) {
        return badge({ limit: "limited", separate: "separated", isolate: "isolated" }[cube.quarantine.measure], "bad");
    }
    if (cube.state === "running" && cube.health?.condition === "unhealthy")
        return badge("does not work", "bad");
    if (cube.state === "running" && cube.health?.condition === "starting")
        return badge("getting ready", "busy");
    if (cube.state === "planned" && cube.planned?.failed)
        return badge("failed", "bad");
    return badge(cube.state === "new" ? "never started" : cube.state, TONES[cube.state]);
}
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
        const link = element("a", { href: "#storage" }, "Move the logs to another disk");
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
        const link = element("a", { href: "#alerts" }, "Alerts");
        all.push(notice("warn", `An alert could not be sent: ${failure}. `, link, "."));
    }
    if (server.egress.problem) {
        const link = element("a", { href: "#egress" }, "Look at it");
        all.push(notice("bad", `${server.egress.problem}. `, link, "."));
    }
    for (const { name, daysLeft, automatic, trouble, problem } of server.sites) {
        if (problem) {
            const text = `${name} does not work: ${problem}. To try again, restart the Cube ingress.`;
            all.push(notice("bad", text));
            continue;
        }
        if (automatic) {
            const link = element("a", { href: "#ingress" }, "Look at it");
            const text = `The certificate of ${name} could not be fetched: ${trouble}. `;
            if (trouble)
                all.push(notice(daysLeft === null ? "bad" : "warn", text, link, "."));
            continue;
        }
        if (daysLeft !== null && daysLeft > 14)
            continue;
        const when = (daysLeft ?? -1) < 0 ? "is missing or has expired" : `expires in ${daysLeft} days`;
        const link = element("a", { href: "#ingress" }, "Replace it");
        all.push(notice("warn", `The certificate of ${name} ${when}. `, link, "."));
    }
    if (!server.protected) {
        const text = "No security chip is used. After a restored backup, removed accounts and keys are valid again.";
        all.push(notice("warn", text));
    }
    return all;
}
/** One number with its name, and a bar if it has a limit. */
function tile(name, value, about, part) {
    const bar = part === undefined
        ? null
        : element("meter", { min: 0, max: 1, high: 0.8, value: part, "aria-label": name });
    return element("div", { class: "tile" }, element("span", { class: "quiet" }, name), element("strong", {}, value), bar, element("span", { class: "hint" }, about));
}
function host({ server }) {
    const { host, cubes } = server;
    const running = cubes.filter((cube) => cube.state === "running").length;
    const tiles = [
        tile("Cubes", `${running} running`, `${cubes.length} in all`),
        host.cpuPercent === null
            ? tile("Processor", "…", `${host.cores} cores`)
            : tile("Processor", `${host.cpuPercent} %`, `of ${host.cores} cores`, host.cpuPercent / 100),
    ];
    if (host.memoryMib !== null) {
        const { memoryMib: used, memoryTotalMib: total } = host;
        tiles.push(tile("Memory", size(used), `of ${size(total)}`, used / total));
    }
    if (host.diskFreeMib !== null && host.diskTotalMib) {
        const { diskFreeMib: free, diskTotalMib: total } = host;
        tiles.push(tile("Disk", `${size(free)} free`, `of ${size(total)}`, 1 - free / total));
    }
    const about = [
        host.system,
        host.version && `Qubefabric version ${host.version}`,
        host.seconds !== null && `started ${duration(host.seconds)} ago`,
    ];
    return section(host.name ?? "This server", element("div", { class: "tiles" }, ...tiles), element("p", { class: "quiet" }, about.filter(Boolean).join(", ")), course(null, host.memoryTotalMib), complete());
}
/** Processor and memory of a Cube, in two cells of a table. */
function used(cube) {
    const memory = cube.usage?.memoryMib ?? cube.memoryMib;
    if (cube.state !== "running")
        return [null, null];
    return [
        cube.usage ? `${cube.usage.cpuPercent} %` : "…",
        memory == null ? "…" : `${size(memory)} of ${size(cube.memoryLimitMib ?? 0)}`,
    ];
}
/** The server on which all of them run, as a line of the same table. */
function below({ server: { host } }) {
    return [
        element("strong", {}, host.name ?? "This server"),
        "Host",
        badge("running", "good"),
        host.cpuPercent === null ? "…" : `${host.cpuPercent} %`,
        host.memoryMib === null ? "…" : `${size(host.memoryMib)} of ${size(host.memoryTotalMib)}`,
        host.seconds === null ? "" : `for ${duration(host.seconds)}`,
    ];
}
/** Ingress and egress. Qubefabric itself needs them, so they have a table of their own. */
function platform({ server }) {
    const ingress = server.cubes.find(({ name }) => name === "ingress");
    const { egress } = server;
    const there = ingress && ingress.state !== "new" ? ingress : undefined;
    const rows = [
        [
            element("a", { href: "#ingress", class: "name" }, "Ingress"),
            there ? state(there) : badge("not set up", ""),
            ...(there ? used(there) : [null, null]),
            there ? detail(there) : element("a", { href: "#ingress" }, "Needed for websites. Set it up"),
        ],
        [
            element("a", { href: "#egress", class: "name" }, "Egress"),
            egressState(egress),
            egress.usage ? `${egress.usage.cpuPercent} %` : null,
            egress.usage ? `${size(egress.usage.memoryMib)} of ${size(egress.memoryLimitMib)}` : null,
            egress.seconds === null ? "" : `for ${duration(egress.seconds)}`,
        ],
    ];
    return section("Ways in and out", element("p", { class: "quiet" }, "They belong to Qubefabric and serve all other Cubes."), table(["Name", "State", "Processor", "Memory", ""], rows, ""));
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
    const { cubes } = overview.server;
    const own = cubes.filter(({ name }) => name !== "ingress");
    const sorted = own.sort((one, other) => one.name.localeCompare(other.name));
    const rows = sorted.map((cube) => [
        element("a", { href: `#cube/${cube.name}`, class: "name" }, cube.name),
        kind(cube),
        state(cube),
        ...used(cube),
        detail(cube),
    ]);
    return [
        ...warnings(overview),
        ...hints(overview),
        ...findings(overview),
        section("Cubes", element("a", { href: "#create", class: "button" }, "New Cube"), table(["Name", "Type", "State", "Processor", "Memory", ""], [below(overview), ...rows], ""), rows.length > 0 ? null : element("p", { class: "quiet" }, "No Cube has been started here yet.")),
        platform(overview),
        host(overview),
    ];
}
