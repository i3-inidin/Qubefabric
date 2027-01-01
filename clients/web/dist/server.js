// Talks to the server. Every request is signed here, in the browser, with a key
// that cannot be read, not even by this page.
import { bytes, forPurpose, join, list } from "./format.js";
import { expect } from "./pending.js";
/** The order is still being carried out. */
export const RUNNING = 5;
/** The server has refused or could not do something. */
export class Refused extends Error {
}
/** The session has ended. */
export class SignedOut extends Error {
}
async function post(path, body) {
    const response = await fetch(path, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
    }).catch(() => {
        throw new Error("The server cannot be reached.");
    });
    const answer = await response.json().catch(() => ({}));
    if (!response.ok) {
        throw new Error(answer.failed ?? `The server answered with status ${response.status}.`);
    }
    return answer;
}
/** Sends one message. It may depend on the random number of the connection. */
export async function send(message) {
    const opened = (await post("/api/open", {}));
    const content = await message(opened.nonce);
    return (await post(`/api/send/${opened.channel}`, content));
}
let current;
/** How this person can confirm something. */
let means = { passkey: true, service: null };
/** Remembers what the person has for confirming. */
export function confirmWith({ me }) {
    means = { passkey: me.passkeys.length > 0 || !me.external, service: me.external };
}
/** How this person can confirm something. */
export function waysToConfirm() {
    return means;
}
/** Uses this session from now on. */
export function use(session) {
    current = session;
}
/** Asks for something within the session. */
export async function request(command) {
    const session = current;
    if (!session)
        throw new SignedOut("Please sign in.");
    const body = JSON.stringify(command);
    const reply = await expect(send(async (nonce) => {
        const content = join(bytes(nonce), bytes(session.name), bytes(body));
        const signature = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, session.key, forPurpose("request", content));
        return { kind: "request", session: session.name, body, signature: list(signature) };
    }));
    if (reply.kind === "result" && reply.code !== 0 && reply.text.includes("please sign in")) {
        throw new SignedOut(reply.text);
    }
    return reply;
}
/** Asks for a text. */
export async function text(command) {
    const reply = await request(command);
    if (reply.kind !== "result")
        throw new Error("The server gave an unexpected answer.");
    if (reply.code !== 0)
        throw new Refused(reply.text);
    return reply.text;
}
/** Asks for data. */
export async function data(command) {
    const reply = await request(command);
    if (reply.kind === "data")
        return reply.data;
    throw new Refused(reply.kind === "result" ? reply.text : "The server gave an unexpected answer.");
}
