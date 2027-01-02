// What is known about disks and partitions, for all pages that need it.
import { choice, element, tell } from "./page.js";
import { data } from "./server.js";
/** What was seen last. Nobody has to look at an empty page in the meantime. */
let latest = null;
/** Shows something about the disks. They may be slow, so it comes a bit later. */
export function withSpace(show) {
    const wait = element("p", { class: "quiet" }, "Looking at the disks …");
    const whole = element("div", {}, ...(latest ? show(latest) : [wait]));
    data({ ask: "storage" })
        .then((space) => {
        const same = JSON.stringify(space) === JSON.stringify(latest);
        latest = space;
        if (!same || whole.contains(wait))
            whole.replaceChildren(...show(space));
    })
        .catch(tell);
    return whole;
}
const OWN = "The disk of the server itself";
/** Chooses the partition for a new volume. Nothing to choose, nothing to see. */
export function placeField({ server }, machine, before) {
    const { names, cubes, machines } = server.partitions;
    const usual = (machine ? machines : cubes) ?? OWN.toLowerCase();
    const known = before && !names.includes(before) ? [before, ...names] : names;
    const input = choice("Partition", [["usual", `As usual: ${usual}`], ["own", OWN], ...known.map((one) => [`on ${one}`, one])], before === undefined || before === null ? "usual" : before === "" ? "own" : `on ${before}`);
    input.whole.hidden = known.length === 0;
    const value = () => {
        const chosen = input.input.value;
        if (chosen === "usual")
            return {};
        return { partition: chosen === "own" ? "" : chosen.slice(3) };
    };
    return { whole: input.whole, value };
}
/** The partition that a template is meant for, chosen on another page. */
let meant = null;
export function intend(partition, sizeMib) {
    meant = { partition, sizeMib };
}
/** Name and room of it, as long as it exists. */
export function intended({ server }) {
    return meant && server.partitions.names.includes(meant.partition) ? meant : null;
}
