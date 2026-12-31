// What Cubes may reach on the internet, and what can be reached from there.

import { addressSection } from "./address.js";
import { chooser, events, form, number } from "./choice.js";
import { give, type Order } from "./orders.js";
import { button, element, field, notice, section, table } from "./page.js";
import type { Overview } from "./server.js";
import { websites } from "./sites.js";

type Change = (order: Order, title: string) => Promise<void>;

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
    websites(overview, names, change),
    ports(overview, names, change),
    addressSection(overview, change),
    events(["internet"]),
  ];
}
