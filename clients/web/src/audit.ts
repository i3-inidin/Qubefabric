// Who did what, and when.

import { moment } from "./format.js";
import { badge, button, element, notice, table, tell } from "./page.js";
import { data } from "./server.js";

/** The latest entries, newest first. */
interface Reading {
  total: number;
  damage: string[];
  lines: {
    time: number;
    entry: { actor: string; action: string; target: string; step: string; detail: string };
  }[];
}

const TONES: Record<string, string> = {
  confirmed: "busy",
  done: "good",
  failed: "bad",
  refused: "warn",
  unclear: "bad",
};
const FIRST = 50;

/** The page. */
export function auditPage(): Node[] {
  const list = element("div", {}, element("p", { class: "quiet" }, "Reading …"));
  const load = async (last: number) => {
    const reading = await data<Reading>({ ask: "entries", last });
    const rows = reading.lines.map(({ time, entry }) => [
      element("time", {}, moment(time)),
      entry.actor,
      entry.action,
      entry.target,
      badge(entry.step, TONES[entry.step] ?? ""),
      entry.detail,
    ]);
    const damage = reading.damage.length
      ? notice("bad", `The audit was damaged or changed: ${reading.damage.join(", ")}`)
      : notice("good", `${reading.total} entries, complete.`);
    const more = last < 1000 && reading.total > last;
    list.replaceChildren(
      damage,
      table(["Time", "Who", "What", "Where", "Result", ""], rows, "Nothing has happened yet."),
      more ? button("Show more", () => load(1000), "plain") : "",
    );
  };
  load(FIRST).catch(tell);
  return [
    element("div", { class: "title" }, element("h1", {}, "Audit")),
    button("Read again", () => load(FIRST), "plain"),
    list,
  ];
}
