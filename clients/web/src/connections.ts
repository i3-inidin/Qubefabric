// Who may reach whom.

import { give } from "./orders.js";
import { button, element, field, section, table, tell } from "./page.js";
import { type Overview, text } from "./server.js";

function chooser(label: string, names: string[]) {
  const input = element(
    "select",
    { required: true },
    ...names.map((name) => element("option", {}, name)),
  );
  return { whole: element("label", {}, element("span", {}, label), input), input };
}

function events(names: string[]): HTMLElement {
  const which = chooser("Cube", names);
  const words = element("pre", { class: "output", tabindex: 0 }, "");
  const load = async () => {
    const said = await text({ ask: "connectionLog", cube: which.input.value });
    words.textContent = said || "Nothing has happened yet.";
  };
  which.input.addEventListener("change", () => load().catch(tell));
  if (names.length > 0) load().catch(tell);
  return section("What happened", which.whole, button("Read again", load, "plain"), words);
}

/** The page. */
export function connectionsPage(overview: Overview, refresh: () => void): Node[] {
  const { cubes, connections } = overview.server;
  const names = cubes.map((cube) => cube.name).sort();
  const change = (order: string, rule: { from: string; to: string; port: string }) => {
    const title = order === "allow" ? "Allow a connection" : "Withdraw a connection";
    const { from, to, port } = rule;
    return give({ order, from, to, port }, title).then(refresh);
  };
  const rows = connections.map((rule) => [
    rule.from,
    `→ ${rule.to}`,
    String(rule.port),
    button("Withdraw", () => change("withdraw", { ...rule, port: String(rule.port) }), "danger"),
  ]);
  const from = chooser("From", names);
  const to = chooser("To", names);
  to.input.selectedIndex = Math.min(1, names.length - 1);
  const port = field("Port", { type: "number", min: 1, max: 65535, required: true });
  const form = element("form", { class: "fields" }, from.whole, to.whole, port.whole);
  const allow = button("Allow", async () => {
    if (!form.reportValidity()) return;
    const rule = { from: from.input.value, to: to.input.value, port: port.input.value };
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
    events(names),
  ];
}
