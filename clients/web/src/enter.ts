// Getting in: signing in with a passkey, and adding one with an invitation.

import { bytes, join, list } from "./format.js";
import { button, element, notice, tell } from "./page.js";
import { create, prove } from "./passkey.js";
import { type IdentityService, type Reply, Refused, type Session, send, use } from "./server.js";
import { offered, openWindow, title, vouch } from "./voucher.js";

/** The session outlives a reload of the page. Its key cannot be read. */
const STORE = "session";

function store<T>(mode: IDBTransactionMode, work: (store: IDBObjectStore) => IDBRequest<T>) {
  return new Promise<T>((resolve, reject) => {
    const opening = indexedDB.open("qubefabric", 1);
    opening.onupgradeneeded = () => opening.result.createObjectStore(STORE);
    opening.onerror = () => reject(opening.error);
    opening.onsuccess = () => {
      const base = opening.result;
      const done = work(base.transaction(STORE, mode).objectStore(STORE));
      done.onsuccess = () => resolve(done.result);
      done.onerror = () => reject(done.error);
      done.transaction?.addEventListener("complete", () => base.close());
    };
  });
}

/** Continues the session from before, if there is one. */
export async function restore(): Promise<boolean> {
  const session = await store<Session | undefined>("readonly", (all) => all.get(STORE));
  use(session);
  return session !== undefined;
}

/** Forgets the session in this browser. */
export async function forget(): Promise<void> {
  use(undefined);
  await store("readwrite", (all) => all.delete(STORE));
}

function expect<K extends Reply["kind"]>(reply: Reply, kind: K): Extract<Reply, { kind: K }> {
  if (reply.kind === kind) return reply as Extract<Reply, { kind: K }>;
  throw new Refused(reply.kind === "result" ? reply.text : "The server gave an unexpected answer.");
}

/** Opens a session with whatever `message` makes of the random number and the key. */
async function open(
  message: (challenge: string, key: number[], content: Uint8Array) => Promise<object>,
): Promise<void> {
  const { challenge } = expect(await send(() => ({ kind: "begin" })), "challenge");
  const pair = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, false, [
    "sign",
    "verify",
  ]);
  const key = new Uint8Array(await crypto.subtle.exportKey("spki", pair.publicKey));
  const made = await message(challenge, list(key), join(bytes(challenge), key));
  const reply = await send(() => made);
  const session = { name: expect(reply, "signedIn").session, key: pair.privateKey };
  await store("readwrite", (all) => all.put(session, STORE));
  use(session);
}

const withPasskey = () =>
  open(async (challenge, sessionKey, content) => {
    const proof = await prove("sign-in", content);
    return { kind: "signInWithPasskey", challenge, sessionKey, proof };
  });

const withService = (service: IdentityService) => {
  const place = openWindow();
  return open(async (challenge, sessionKey, content) => {
    const voucher = await vouch(service, place, "sign-in", content);
    return { kind: "signInExternal", challenge, sessionKey, voucher };
  }).catch((error) => {
    place.close();
    throw error;
  });
};

function frame(...children: (Node | string)[]): HTMLElement {
  const logo = element("img", { src: "/icon.svg", alt: "", width: 56, height: 56 });
  return element("main", { class: "enter" }, logo, element("h1", {}, "Qubefabric"), ...children);
}

/** The page for signing in. */
export function signInPage(entered: () => void, reason = ""): HTMLElement {
  const other = element("div", {});
  offered().then((service) => {
    if (!service) return;
    const label = `Sign in with ${title(service)}`;
    other.append(button(label, () => withService(service).then(entered), "large plain"));
  }, tell);
  return frame(
    reason ? notice("warn", reason) : "",
    element("p", {}, "Sign in with the passkey of this device."),
    button("Sign in", () => withPasskey().then(entered), "large"),
    other,
    element(
      "details",
      {},
      element("summary", {}, "No passkey yet?"),
      element("p", {}, "Sign in on the command line and create an invitation there:"),
      element("pre", {}, "qf role activate accounts\nqf passkey add <name of this device>"),
    ),
  );
}

/** The page behind an invitation. */
export async function invitationPage(code: string, done: () => void): Promise<HTMLElement> {
  const reply = await send(() => ({ kind: "invitation", code }));
  if (reply.kind !== "invited") {
    const text = reply.kind === "result" ? reply.text : "This invitation is not valid.";
    return frame(notice("bad", text), button("To the sign-in page", done, "plain"));
  }
  const { account, name } = reply;
  const enroll = async () => {
    const made = await create(code, account, name);
    const answer = expect(await send(() => ({ kind: "enroll", code, made })), "result");
    if (answer.code !== 0) throw new Refused(answer.text);
    done();
  };
  return frame(
    element("p", {}, "You are adding the passkey ", element("strong", {}, name), " to the account "),
    element("p", { class: "name" }, account),
    element("p", {}, "Your device will ask for a finger, a face or a PIN."),
    button("Create passkey", enroll, "large"),
  );
}
