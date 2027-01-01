// Websites of this server and their certificates.

import { chooser, form, number } from "./choice.js";
import { settings } from "./manner.js";
import type { Order } from "./orders.js";
import { badge, button, element, field, notice, section, table } from "./page.js";
import type { Overview } from "./server.js";

/** Days from which on an old certificate is worth a warning. */
const SOON = 14;

type Site = Overview["server"]["sites"][number];
type Change = (order: Order, title: string) => Promise<void>;

function file(label: string) {
  return field(label, { type: "file", required: true, accept: ".pem,.crt,.cer,.key" }, "PEM");
}

/** Reads a chosen file. */
async function chosen(input: HTMLInputElement): Promise<string> {
  return (await input.files?.[0]?.text()) ?? "";
}

/** Whether the server fetches the certificate. If not, two files are needed. */
export function origin() {
  const own = element("input", { type: "checkbox" });
  const certificate = file("Certificate");
  const key = file("Its private key");
  const files = [certificate, key];
  const adapt = () => {
    for (const { whole, input } of files) {
      whole.hidden = !own.checked;
      input.disabled = !own.checked;
    }
  };
  own.addEventListener("change", adapt);
  adapt();
  const choice = element(
    "label",
    { class: "check" },
    own,
    element(
      "span",
      {},
      "I have a certificate of my own",
      element(
        "span",
        { class: "hint" },
        "Without one, this server fetches it from an authority and renews it in time.",
      ),
    ),
  );
  /** Both files, or two empty texts if the server is to fetch one. */
  const read = async () =>
    own.checked
      ? { certificate: await chosen(certificate.input), key: await chosen(key.input) }
      : { certificate: "", key: "" };
  return { parts: [choice, certificate.whole, key.whole], read };
}

/** How a website is doing, in one word and a sentence if there is more to say. */
export function state({
  daysLeft,
  automatic,
  trouble,
  problem,
}: Pick<Site, "daysLeft" | "automatic" | "trouble" | "problem">): HTMLElement {
  const more = problem ? `Not working: ${problem}.` : trouble ? `${trouble}.` : "";
  const word = (): HTMLElement => {
    if (daysLeft === null) {
      return automatic && !trouble
        ? badge("certificate is being fetched", "")
        : badge("no certificate", "bad");
    }
    if (daysLeft < 0) return badge("certificate expired", "bad");
    const late = automatic ? Boolean(trouble) : daysLeft <= SOON;
    return badge(`certificate valid for ${daysLeft} days`, late ? "warn" : "good");
  };
  const care = automatic ? "Renewed by this server" : "Renewed by you";
  return element(
    "div",
    {},
    word(),
    element("div", { class: "quiet" }, care),
    more && element("div", {}, more),
  );
}

function renewal(site: Site, change: Change): HTMLElement {
  const { name, automatic } = site;
  const fetch = () =>
    change(
      { order: "setCertificate", name, certificate: "", key: "" },
      `Fetch a certificate for ${name}`,
    );
  const certificate = file("Your certificate");
  const key = file("Its private key");
  const send = async () => {
    const order = {
      order: "setCertificate",
      name,
      certificate: await chosen(certificate.input),
      key: await chosen(key.input),
    };
    await change(order, `Replace the certificate of ${name}`);
  };
  return element(
    "details",
    {},
    element("summary", {}, "Replace the certificate"),
    button(automatic ? "Fetch a new one now" : "Let this server fetch and renew it", fetch, "plain"),
    form("Use this one", send, certificate.whole, key.whole),
  );
}

function authority(change: Change): HTMLElement {
  const address = field(
    "Address of its directory",
    { required: true, placeholder: "https://ca.example.org/acme/directory" },
    "It must speak ACME. The word default stands for Let's Encrypt.",
  );
  const certificate = field(
    "Its own certificate",
    { type: "file", accept: ".pem,.crt,.cer" },
    "PEM, only if this server does not know it",
  );
  const send = async () => {
    const order = {
      order: "setAuthority",
      address: address.input.value.trim(),
      certificate: await chosen(certificate.input),
    };
    await change(order, "Ask another authority for certificates");
  };
  return element(
    "details",
    {},
    element("summary", {}, "Fetch certificates from another authority"),
    form("Use it", send, address.whole, certificate.whole),
  );
}

/** The part of the page about the way in. */
export function websites({ server }: Overview, names: string[], change: Change): HTMLElement {
  const remove = (name: string) => () =>
    change({ order: "removeSite", name }, `Remove the website ${name}`);
  const others = names.filter((other) => other !== "ingress");
  const rows = server.sites.map((site) => [
    element(
      "a",
      { href: `https://${site.name}`, rel: "noreferrer", target: "_blank" },
      site.name,
    ),
    element("div", {}, `${site.cube}:${site.port}`, settings(site, others, change)),
    element("div", {}, state(site), renewal(site, change)),
    button("Remove", remove(site.name), "danger"),
  ]);
  const name = field("Name", { required: true, placeholder: "www.example.org" });
  const cube = chooser("Cube with the pages", others);
  const port = number("Its port");
  const proof = origin();
  const publish = async () => {
    const order = {
      order: "addSite",
      name: name.input.value.trim(),
      cube: cube.input.value,
      port: port.input.value,
      ...(await proof.read()),
    };
    await change(order, "Publish a website");
  };
  const receiver = server.cubes.find((other) => other.name === "ingress");
  const missing =
    server.sites.length > 0 && receiver?.state !== "running"
      ? notice("warn", "The Cube ingress is not running. Without it nobody gets the pages.")
      : null;
  return section(
    "Websites",
    element(
      "p",
      { class: "quiet" },
      "The name has to lead to this server, and its ports 80 and 443 have to be reachable.",
    ),
    missing,
    table(["Name", "Pages from", "Certificate", ""], rows, "None."),
    form("Publish", publish, name.whole, cube.whole, port.whole, ...proof.parts),
    authority(change),
  );
}
