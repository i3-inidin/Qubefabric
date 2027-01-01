// Who did what, and when.

import { moment } from "./format.js";
import { badge, button, element, extra, field, notice, table, tell } from "./page.js";
import { data, text } from "./server.js";

/** The latest entries, newest first. */
interface Reading {
  total: number;
  damage: string[];
  /** So many older ones were removed because they had become too old. */
  removed: number;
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

/** What became of one order. Its name is shown when it is given on the command line. */
function order(): HTMLElement {
  const name = field("Name of the order", { required: true });
  const answer = element("pre", {});
  const look = async () => {
    answer.textContent = await text({ ask: "order", order: name.input.value.trim() }).catch(
      (error: Error) => error.message,
    );
  };
  return extra("What became of an order", "Look it up", [name.whole, answer], look);
}

/** The page. */
export function auditPage(): Node[] {
  const find = field("Search", { type: "search", placeholder: "for example a name" });
  const list = element("div", {}, element("p", { class: "quiet" }, "Reading …"));
  const load = async (last: number) => {
    const reading = await data<Reading>({ ask: "entries", last, find: find.input.value.trim() });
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
      : notice(
          "good",
          `${reading.total} entries, complete.`,
          reading.removed ? ` ${reading.removed} older ones were removed, as you have decided.` : "",
        );
    const more = last < 1000 && rows.length === last;
    list.replaceChildren(
      damage,
      table(["Time", "Who", "What", "Where", "Result", ""], rows, "There is no such entry."),
      more ? button("Show more", () => load(1000), "plain") : "",
    );
  };
  find.input.addEventListener("change", () => load(FIRST).catch(tell));
  load(FIRST).catch(tell);
  return [
    element("div", { class: "title" }, element("h1", {}, "Audit")),
    element("div", { class: "fields" }, find.whole, button("Read again", () => load(FIRST), "plain")),
    order(),
    list,
  ];
}
