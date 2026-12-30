// Parts that several pages share: a choice of Cubes, and what has happened.

import { button, element, section, tell } from "./page.js";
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
