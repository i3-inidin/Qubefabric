// The gateway between Cubes and the internet, and what Cubes may reach there.

import { course } from "./chart.js";
import { chooser, events, form } from "./choice.js";
import { duration } from "./format.js";
import { give, type Order } from "./orders.js";
import { badge, button, element, extra, facts, field, notice, section, table } from "./page.js";
import type { Egress, Overview } from "./server.js";

type Change = (order: Order, title: string) => Promise<void>;

/** Its state in one word. */
export function egressState({ running, problem }: Egress): HTMLElement {
  if (!running) return badge("not running", "bad");
  return problem ? badge("running, with a problem", "warn") : badge("running", "good");
}

function permissions({ server }: Overview, names: string[], change: Change): HTMLElement {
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
    "example.org, *.example.org, 192.0.2.0/24, each with :443 for one port only, and with /udp for UDP. " +
      "A service in your own network needs its address: 10.0.0.5:5432",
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

function limits(egress: Egress, change: Change): HTMLElement {
  const memory = field("Memory in MiB", {
    type: "number",
    min: 256,
    max: 65536,
    required: true,
    value: egress.memoryLimitMib,
  });
  const processor = field(
    "Processor in percent",
    { type: "number", min: 50, max: 6400, value: egress.cpuLimitPercent ?? "", placeholder: "no limit" },
    "100 is one complete core. Empty: no limit",
  );
  const send = () =>
    change(
      {
        order: "limitGateway",
        memory: memory.input.value,
        processor: processor.input.value || "none",
      },
      "Limits of the gateway",
    );
  return extra("Change its limits", "Look at what will happen", [memory.whole, processor.whole], send);
}

function gateway(egress: Egress, change: Change): HTMLElement {
  const restart = () => change({ order: "restartGateway" }, "Restart the gateway");
  const processor = egress.cpuLimitPercent === null ? "no limit" : `${egress.cpuLimitPercent} %`;
  return section(
    "The gateway",
    element(
      "p",
      { class: "quiet" },
      "A program of Qubefabric with an identity and limits of its own, like a Cube. It works " +
        "in the network of the server, needs no image and is there by itself. It also brings " +
        "visitors to ingress and to open ports. It never looks into the data.",
    ),
    facts([
      ["Run", egress.run],
      ["Now", egress.seconds === null ? null : `for ${duration(egress.seconds)}`],
      ["Processor", `${egress.usage?.cpuPercent ?? 0} %, limit: ${processor}`],
      ["Memory", `${egress.usage?.memoryMib ?? 0} MiB, limit: ${egress.memoryLimitMib} MiB`],
      ["At most", "2048 connections in each direction, 768 of them for one Cube"],
    ]),
    limits(egress, change),
    element(
      "div",
      { class: "buttons left" },
      egress.running ? button("Restart", restart, "danger") : null,
    ),
  );
}

/** One of its pages. */
export function egressPage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const { egress, cubes } = overview.server;
  const names = cubes.map((cube) => cube.name).sort();
  const change: Change = (order, title) => give(order, title).then(refresh);
  const parts: Record<string, () => HTMLElement> = {
    gateway: () => gateway(egress, change),
    usage: () => section("Usage", course("internet", egress.memoryLimitMib)),
    events: () => events(["internet"]),
  };
  const part = parts[sub];
  return [
    element("div", { class: "title" }, element("h1", {}, "Egress"), egressState(egress)),
    ...(egress.running
      ? []
      : [notice("bad", "The gateway is not running. Nobody gets in or out at the moment.")]),
    ...(egress.problem ? [notice("bad", `${egress.problem}.`)] : []),
    ...(part
      ? [part()]
      : [
          element(
            "p",
            { class: "quiet" },
            "The way out. No Cube reaches the internet unless it is listed here.",
          ),
          permissions(overview, names, change),
        ]),
  ];
}
