// What Cubes may reach on the internet, and what can be reached from there.

import { chooser, events } from "./choice.js";
import { give, type Order } from "./orders.js";
import { badge, button, element, field, notice, section, table } from "./page.js";
import type { Overview } from "./server.js";

/** Days from which on an old certificate is worth a warning. */
const SOON = 14;

type Change = (order: Order, title: string) => Promise<void>;

/** A form that never leaves the page. `send` only runs for complete fields. */
function form(label: string, send: () => Promise<void>, ...fields: Node[]): HTMLFormElement {
  const whole = element("form", { class: "fields" }, ...fields);
  whole.addEventListener("submit", (event) => event.preventDefault());
  whole.append(
    button(label, async () => {
      if (whole.reportValidity()) await send();
    }),
  );
  return whole;
}

function number(label: string, hint = "") {
  return field(label, { type: "number", min: 1, max: 65535, required: true }, hint);
}

function file(label: string) {
  return field(label, { type: "file", required: true, accept: ".pem,.crt,.cer,.key" }, "PEM");
}

/** Reads a chosen file. */
async function chosen(input: HTMLInputElement): Promise<string> {
  return (await input.files?.[0]?.text()) ?? "";
}

function outward({ server }: Overview, names: string[], change: Change): HTMLElement {
  const withdraw = (cube: string, to: string) => () =>
    change({ order: "withdrawInternet", cube, to }, "Withdraw a way out");
  const rows = server.exits.map(({ from, to }) => [
    from,
    to === "*" ? "everything" : to,
    button("Withdraw", withdraw(from, to), "danger"),
  ]);
  const cube = chooser("Cube", names);
  const target = field(
    "Target",
    { placeholder: "everything" },
    "example.org, *.example.org, 192.0.2.0/24, each with :443 for one port only",
  );
  const allow = () => {
    const to = target.input.value.trim() || "*";
    return change({ order: "allowInternet", cube: cube.input.value, to }, "Allow a way out");
  };
  return section(
    "Cubes that may reach the internet",
    table(["Cube", "Target", ""], rows, "None. Every Cube is cut off from the internet."),
    form("Allow", allow, cube.whole, target.whole),
  );
}

function validity(days: number | null): HTMLElement {
  if (days === null) return badge("no certificate", "bad");
  if (days < 0) return badge("certificate expired", "bad");
  return badge(`certificate valid for ${days} days`, days > SOON ? "good" : "warn");
}

function replacement(name: string, change: Change): HTMLElement {
  const certificate = file("New certificate");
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
    form("Replace", send, certificate.whole, key.whole),
  );
}

function sites({ server }: Overview, names: string[], change: Change): HTMLElement {
  const remove = (name: string) => () =>
    change({ order: "removeSite", name }, `Remove the website ${name}`);
  const rows = server.sites.map(({ name, cube, port, daysLeft, problem }) => [
    element("a", { href: `https://${name}`, rel: "noreferrer", target: "_blank" }, name),
    `${cube}:${port}`,
    element("div", {}, problem ? `not working: ${problem}` : validity(daysLeft), replacement(name, change)),
    button("Remove", remove(name), "danger"),
  ]);
  const name = field("Name", { required: true, placeholder: "www.example.org" });
  const cube = chooser(
    "Cube with the pages",
    names.filter((other) => other !== "ingress"),
  );
  const port = number("Its port");
  const certificate = file("Certificate");
  const key = file("Its private key");
  const publish = async () => {
    const order = {
      order: "addSite",
      name: name.input.value.trim(),
      cube: cube.input.value,
      port: port.input.value,
      certificate: await chosen(certificate.input),
      key: await chosen(key.input),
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
    missing,
    table(["Name", "Pages from", "", ""], rows, "None."),
    form(
      "Publish",
      publish,
      name.whole,
      cube.whole,
      port.whole,
      certificate.whole,
      key.whole,
    ),
  );
}

function ports({ server }: Overview, names: string[], change: Change): HTMLElement {
  const close = (port: number) => () =>
    change({ order: "closePort", port: String(port) }, `Close port ${port}`);
  const rows = server.ports.map(({ port, cube, at, proxyProtocol }) => [
    String(port),
    `→ ${cube}:${at}`,
    proxyProtocol ? "learns the address of visitors" : "",
    button("Close", close(port), "danger"),
  ]);
  const port = number("Port of this server");
  const cube = chooser("Leads to the Cube", names);
  const at = number("Port of the Cube");
  const introduce = element("input", { type: "checkbox" });
  const open = () => {
    const order = {
      order: "openPort",
      port: port.input.value,
      cube: cube.input.value,
      at: at.input.value,
      proxyProtocol: introduce.checked,
    };
    return change(order, "Open a port");
  };
  return section(
    "Open ports",
    element(
      "p",
      { class: "quiet" },
      "For everything that is no website. Whoever connects talks to the program itself.",
    ),
    table(["Port", "Leads to", "", ""], rows, "None."),
    form(
      "Open",
      open,
      port.whole,
      cube.whole,
      at.whole,
      element(
        "label",
        { class: "check" },
        introduce,
        " The program expects the PROXY protocol with the address of each visitor",
      ),
    ),
  );
}

/** The page. */
export function internetPage(overview: Overview, refresh: () => void): Node[] {
  const names = overview.server.cubes.map((cube) => cube.name).sort();
  const change: Change = (order, title) => give(order, title).then(refresh);
  const stopped = overview.server.gateway
    ? overview.server.gatewayProblem
      ? [notice("bad", `${overview.server.gatewayProblem}.`)]
      : []
    : [notice("bad", "The gateway is not running. Nobody gets in or out at the moment.")];
  return [
    element("h1", {}, "Internet"),
    element(
      "p",
      { class: "quiet" },
      "No Cube reaches the internet or is reached from there unless it is listed here.",
    ),
    ...stopped,
    outward(overview, names, change),
    sites(overview, names, change),
    ports(overview, names, change),
    events(["internet"]),
  ];
}
