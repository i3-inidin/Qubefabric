// Cutting a Cube off when something is wrong with it, and taking that back.

import { give } from "./orders.js";
import { button, element, extra, field, notice } from "./page.js";
import type { Cube } from "./server.js";

const MEASURES: [string, string][] = [
  ["limit", "Limit: no new connections, who is connected may finish"],
  ["separate", "Separate: no connections at all, its program runs on"],
  ["isolate", "Isolate: no connections, and its program is frozen as evidence"],
];

/** That it is cut off, with the way back. */
export function cutOff(cube: Cube, refresh: () => void): HTMLElement | null {
  const present = cube.quarantine;
  if (!present) return null;
  const word = { limit: "limited", separate: "separated", isolate: "isolated" }[present.measure];
  const since = new Date(present.since * 1000).toLocaleString();
  const release = () =>
    give({ order: "releaseCube", cube: cube.name }, `Release ${cube.name}`).then(refresh);
  return notice(
    "bad",
    element("strong", {}, `This Cube is ${word}. `),
    `Since ${since} by ${present.by}: ${present.reason} `,
    button("Release it", release, "plain"),
  );
}

/** The part of its page where somebody decides that. */
export function incident(cube: Cube, refresh: () => void): HTMLElement {
  const measure = element(
    "select",
    { required: true },
    ...MEASURES.map(([value, words]) => element("option", { value }, words)),
  );
  const reason = field("Reason", { placeholder: "What you have noticed", maxlength: 500 });
  const order = async () => {
    const title = `Cut ${cube.name} off`;
    const wish = {
      order: "confineCube",
      cube: cube.name,
      measure: measure.value,
      reason: reason.input.value.trim(),
    };
    if (await give(wish, title)) refresh();
  };
  return extra(
    "Something is wrong: cut it off",
    "Look at what will happen",
    [element("label", { class: "all" }, element("span", {}, "How far"), measure), reason.whole],
    order,
  );
}
