// Who may reach whom.

import { chooser, events, portField } from "./choice.js";
import { give } from "./orders.js";
import { button, element, section, table } from "./page.js";
import type { Overview } from "./server.js";

/** One of its pages. */
export function connectionsPage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const { cubes, connections } = overview.server;
  const names = cubes.map((cube) => cube.name).sort();
  if (sub === "events") return [element("h1", {}, "Connections"), events(names)];
  const change = (order: string, rule: { from: string; to: string; port: string }) => {
    const title = order === "allow" ? "Allow a connection" : "Withdraw a connection";
    const { from, to, port } = rule;
    return give({ order, from, to, port }, title).then(refresh);
  };
  const rows = connections.map((rule) => [
    rule.from,
    `→ ${rule.to}`,
    rule.port,
    button("Withdraw", () => change("withdraw", rule), "danger"),
  ]);
  const from = chooser("From", names);
  const to = chooser("To", names);
  to.input.selectedIndex = Math.min(1, names.length - 1);
  const port = portField("Port");
  const form = element("form", { class: "fields" }, from.whole, to.whole, port.port, port.kind);
  const allow = button("Allow", async () => {
    if (!form.reportValidity()) return;
    const rule = { from: from.input.value, to: to.input.value, port: port.value() };
    await change("allow", rule);
  });
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(allow);
  return [
    element("h1", {}, "Connections"),
    element(
      "p",
      { class: "quiet" },
      "Everything is refused unless it is listed here. Between two Cubes all data is encrypted.",
    ),
    section("Allowed", table(["From", "To", "Port", ""], rows, "No connection is allowed.")),
    section("Allow another one", form),
  ];
}
