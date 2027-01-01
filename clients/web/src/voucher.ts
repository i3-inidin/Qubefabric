// An identity service elsewhere vouches for a person. That happens in a window of its
// own, so this page keeps what it is doing.

import { bytes, checksum, forPurpose } from "./format.js";
import { element } from "./page.js";
import { type IdentityService, Refused, send } from "./server.js";

/** The page to which the service sends people back. It hands its answer over and closes. */
export const BACK = "/external";
const CHANNEL = "external";
/** As long as the server waits. */
const PATIENCE = 10 * 60 * 1000;

/** What the service has given the browser. The fields are in the order of the protocol. */
export interface Voucher {
  code: string;
  verifier: string;
  origin: string;
}

/** The form for web addresses. */
function webText(data: Uint8Array): string {
  const text = btoa(String.fromCharCode(...data));
  return text.replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

/** Name of the service for people. */
export function title(service: IdentityService): string {
  return new URL(service.issuer).host;
}

/** The service with which people can sign in here, if there is one. */
export async function offered(): Promise<IdentityService | null> {
  const reply = await send(() => ({ kind: "external" }));
  return reply.kind === "data" ? (reply.data as IdentityService | null) : null;
}

/** Opens the window for the service. Browsers only allow that right after a click. */
export function openWindow(): Window {
  const opened = window.open("about:blank", "_blank", "popup,width=520,height=720");
  if (opened) return opened;
  throw new Error("Your browser has blocked the window for signing in. Please allow it for this page.");
}

/**
 * Lets the service vouch for the person, for exactly this content. Whoever confirms
 * something has to prove themselves anew there.
 */
export async function vouch(
  service: IdentityService,
  place: Window,
  purpose: "sign-in" | "confirmation",
  content: Uint8Array,
  signal?: AbortSignal,
): Promise<Voucher> {
  const random = () => webText(crypto.getRandomValues(new Uint8Array(32)));
  const [verifier, state] = [random(), random()];
  const address = new URL(service.authorize);
  const fields: Record<string, string> = {
    response_type: "code",
    client_id: service.client,
    redirect_uri: location.origin + BACK,
    scope: service.scopes,
    state,
    nonce: webText(await checksum(forPurpose(purpose, content))),
    code_challenge: webText(await checksum(bytes(verifier))),
    code_challenge_method: "S256",
  };
  if (purpose === "confirmation") Object.assign(fields, { prompt: "login", max_age: "0" });
  for (const [name, value] of Object.entries(fields)) address.searchParams.set(name, value);
  const channel = new BroadcastChannel(CHANNEL);
  try {
    const code = await new Promise<string>((done, fail) => {
      const stop = (text: string) => () => fail(new Error(text));
      setTimeout(stop("Nobody has signed in there. Nothing has happened."), PATIENCE);
      signal?.addEventListener("abort", stop("Nothing has happened."));
      channel.addEventListener("message", ({ data }) => {
        // Somebody may have begun twice.
        if (data.state !== state) return;
        if (data.code) done(data.code);
        else fail(new Refused(`${title(service)} says: ${data.error || "no"}`));
      });
      place.location.href = address.href;
    });
    return { code, verifier, origin: location.origin };
  } finally {
    channel.close();
  }
}

/** Hands the answer of the service over to the page that has asked. */
export function handBack(): HTMLElement {
  const answer = new URLSearchParams(location.search);
  // The code does not stay in the address or in the history.
  history.replaceState(null, "", BACK);
  const text = (name: string) => answer.get(name) ?? "";
  const channel = new BroadcastChannel(CHANNEL);
  channel.postMessage({
    state: text("state"),
    code: text("code"),
    error: [text("error"), text("error_description")].join(" ").trim(),
  });
  channel.close();
  window.close();
  return element(
    "main",
    { class: "enter" },
    element("h1", {}, "Qubefabric"),
    element("p", {}, "Done. You can close this window and go on in the other one."),
    element("a", { href: "/" }, "Or begin here"),
  );
}
