// Parts that several pages share: forms, a choice of Cubes, and what has happened.

import { button, choice, element, field, section, tell } from "./page.js";
import { text } from "./server.js";

/** A list to choose from. */
export function chooser(label: string, names: string[]) {
  const input = element(
    "select",
    { required: true },
    ...names.map((name) => element("option", {}, name)),
  );
  return { whole: element("label", {}, element("span", {}, label), input), input };
}

/** A form that never leaves the page. `send` only runs for complete fields. */
export function form(label: string, send: () => Promise<void>, ...fields: Node[]): HTMLFormElement {
  const whole = element("form", { class: "fields" }, ...fields);
  whole.addEventListener("submit", (event) => event.preventDefault());
  whole.append(
    button(label, async () => {
      if (whole.reportValidity()) await send();
    }),
  );
  return whole;
}

/** An input for a port. */
export function number(label: string, hint = "") {
  return field(label, { type: "number", min: 1, max: 65535, required: true }, hint);
}

/** The latest connections of one of these. */
export function events(names: string[]): HTMLElement {
  const which = chooser("Cube", names);
  const words = element("pre", { class: "output", tabindex: 0 }, "");
  const load = async () => {
    const said = await text({ ask: "connectionLog", cube: which.input.value });
    words.textContent = said || "Nothing has happened yet.";
  };
  which.input.addEventListener("change", () => load().catch(tell));
  if (names.length > 0) load().catch(tell);
  const choice = names.length > 1 ? which.whole : null;
  return section("What happened", choice, button("Read again", load, "plain"), words);
}

/** A port of TCP or UDP. The result is written like `5432` or `53/udp`. */
export function portField(label: string) {
  const port = number(label);
  const kind = choice(
    "Kind",
    [
      ["", "TCP, connections"],
      ["/udp", "UDP, single parcels"],
    ],
    "",
  );
  return { port: port.whole, kind: kind.whole, value: () => port.input.value + kind.input.value };
}

/** Boxes for all roles, with what each of them allows. */
export function boxes(meanings: Record<string, string>, held: string[]) {
  const all = Object.keys(meanings).map((role) =>
    element("input", { type: "checkbox", value: role, checked: held.includes(role) }),
  );
  const labels = all.map((box) =>
    element(
      "label",
      { class: "check" },
      box,
      element("span", {}, box.value, element("span", { class: "hint" }, meanings[box.value] ?? "")),
    ),
  );
  return {
    whole: element("div", { class: "all" }, ...labels),
    chosen: () => all.filter((box) => box.checked).map((box) => box.value),
  };
}
