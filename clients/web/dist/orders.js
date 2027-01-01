// Every change takes the same way: see what would happen, confirm it, and prove
// with a passkey who is confirming if much depends on it.
import { bytes, checksum, hex, join } from "./format.js";
import { button, element, facts, notice } from "./page.js";
import { prove } from "./passkey.js";
import { RUNNING, Refused, request, text, waysToConfirm, } from "./server.js";
import { openWindow, title as nameOf, vouch } from "./voucher.js";
const MINUTES = 60;
/** The account of this person, and the roles that it holds. */
let mine = { account: "", roles: [], may: false };
/** Remembers which roles this person holds. */
export function rolesFrom({ me, server }) {
    const roles = me.roles.map(({ name }) => name);
    const account = server.accounts.find(({ name }) => name === me.account);
    // Whoever gets in through a group has the roles of this group and no others.
    const may = roles.includes("accounts") && Boolean(account) && !account?.groups;
    mine = { account: me.account, roles, may };
}
/** Whether this person does not hold the role yet, but can give it to themselves. */
export function canTake(role) {
    return mine.may && !mine.roles.includes(role);
}
/** What somebody reads who needs a role that is not active. */
export function roleHint(role) {
    return canTake(role)
        ? `This needs the role ${role}, which you do not hold yet. You decide about roles, so you can give it to yourself.`
        : `This needs the role ${role}, which is not active at the moment.`;
}
/** Gives the role to the own account. Such a change takes the usual way as well. */
export async function take(role) {
    const order = { order: "setRoles", account: mine.account, roles: [...mine.roles, role] };
    if (!(await give(order, `Give yourself the role ${role}`)))
        return false;
    mine.roles.push(role);
    return true;
}
/** Activates a role. Whoever does not hold it yet, but may decide so, takes it first. */
export async function activate(role) {
    if (canTake(role) && !(await take(role)))
        return;
    await text({ ask: "activate", role, minutes: MINUTES });
}
/** Leads through an order. Returns the answer, or null if it was not given. */
export function give(order, title) {
    return new Promise((resolve) => {
        const content = element("div", {});
        const dialog = element("dialog", {}, element("h2", {}, title), content);
        let answer = null;
        let busy = false;
        const cancelled = new AbortController();
        dialog.addEventListener("cancel", (event) => {
            if (busy)
                event.preventDefault();
        });
        dialog.addEventListener("close", () => {
            cancelled.abort();
            dialog.remove();
            resolve(answer);
        });
        const show = (...parts) => content.replaceChildren(...parts);
        const buttons = (...all) => element("div", { class: "buttons" }, ...all);
        const close = (label) => button(label, () => dialog.close(), "plain");
        const failed = (error) => {
            busy = false;
            const words = error instanceof Error ? error.message : String(error);
            const again = button("Look again", look);
            show(notice("bad", element("pre", {}, words)), buttons(close("Close"), again));
        };
        const carryOut = async (preview, service) => {
            try {
                const place = service && openWindow();
                const confirmation = await digest(preview, order);
                const { signal } = cancelled;
                let proof = null;
                if (service && place) {
                    show(element("p", { class: "quiet", role: "status" }, "Confirm it in the other window …"), buttons(close("Cancel")));
                    proof = { external: await vouch(service, place, "confirmation", confirmation, signal) };
                }
                else if (preview.needsProof) {
                    proof = { passkey: await prove("confirmation", confirmation, signal) };
                }
                // Closed while the device was asking: nothing is sent any more.
                if (!dialog.open)
                    return;
                busy = true;
                show(element("p", { class: "quiet", role: "status" }, "Being carried out …"));
                answer = await execute(preview, order, `sha256:${hex(confirmation)}`, proof);
                busy = false;
                show(notice("good", element("pre", {}, answer)), buttons(close("Done")));
            }
            catch (error) {
                failed(error);
            }
        };
        const look = async () => {
            try {
                show(element("p", { class: "quiet", role: "status" }, "Looking at what would happen …"));
                const reply = await request({ ask: "preview", order });
                if (reply.kind !== "preview") {
                    throw new Refused(reply.kind === "result" ? reply.text : "unexpected answer");
                }
                show(describe(reply.text), ...decision(reply));
            }
            catch (error) {
                failed(error);
            }
        };
        const decision = (preview) => {
            const role = preview.missingRole;
            if (role) {
                const now = button(`Activate ${role} for ${MINUTES} minutes`, async () => {
                    await activate(role).then(look, failed);
                });
                return [notice("warn", roleHint(role)), buttons(close("Cancel"), now)];
            }
            const { passkey, service } = waysToConfirm();
            const ways = [];
            if (preview.needsProof && service) {
                const look = passkey ? "plain" : "";
                ways.push(button(`Confirm with ${nameOf(service)}`, () => carryOut(preview, service), look));
            }
            if (!preview.needsProof || passkey) {
                const label = preview.needsProof ? "Confirm with passkey" : "Confirm";
                ways.push(button(label, () => carryOut(preview)));
            }
            return [buttons(close("Cancel"), ...ways)];
        };
        document.body.append(dialog);
        dialog.showModal();
        void look();
    });
}
/** Covers exactly what was shown. The server calculates it as well. */
async function digest(preview, order) {
    const fields = [preview.name, JSON.stringify(order), preview.text, preview.base];
    return checksum(join(...fields.map(bytes)));
}
async function execute(preview, order, confirmation, proof) {
    const command = { ask: "execute", preview: preview.name, order, digest: confirmation, proof };
    let reply;
    try {
        reply = await request(command);
        if (reply.kind === "result" && reply.code === RUNNING)
            reply = await findOut(preview.name);
    }
    catch {
        // The answer was lost. The order is never sent again, only asked about.
        reply = await findOut(preview.name);
    }
    if (reply.kind !== "result")
        throw new Error("The server gave an unexpected answer.");
    if (reply.code !== 0)
        throw new Refused(reply.text);
    return reply.text;
}
async function findOut(name) {
    for (let attempts = 0; attempts < 30; attempts += 1) {
        await new Promise((done) => setTimeout(done, 1000));
        const reply = await request({ ask: "order", order: name }).catch(() => undefined);
        if (reply && !(reply.kind === "result" && reply.code === RUNNING))
            return reply;
    }
    throw new Error(`It is unclear what became of the order ${name}. The audit shows it.`);
}
/** Lines start with a word in ten columns. Others belong to the line before. */
function describe(words) {
    const rows = [];
    for (const line of words.split("\n")) {
        const last = rows.at(-1);
        const name = line.slice(0, 10).trim();
        if (last && !/^(\S{1,9}|Signed by)\s+$/.test(line.slice(0, 10))) {
            last[1] += `\n${line.trim()}`;
        }
        else {
            rows.push([name, line.slice(10).trim()]);
        }
    }
    return facts(rows);
}
