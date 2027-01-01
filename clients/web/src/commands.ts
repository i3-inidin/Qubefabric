// Commands that a person runs in a running Cube, and what those have said.

import { split } from "./line.js";
import { give } from "./orders.js";
import { button, element, field, notice, section, tell } from "./page.js";
import { type Cube, text } from "./server.js";

/** Lines of the record on the page. */
const LINES = 500;
/** What was typed last, so that the page can renew itself. */
const latest = new Map<string, string>();

/** The record. It is only read when somebody opens it. */
function record(cube: Cube): HTMLElement {
  const words = element("pre", { class: "output", tabindex: 0 }, "Reading …");
  const whole = element("details", {}, element("summary", {}, "What was run, by whom, and what it said"), words);
  whole.addEventListener("toggle", () => {
    if (!whole.open) return;
    text({ ask: "commands", cube: cube.name, last: LINES })
      .then((said) => {
        words.textContent = said || "Nobody has run a command in it yet.";
        words.scrollTop = words.scrollHeight;
      })
      .catch(tell);
  });
  return whole;
}

/** The part of its page. */
export function commands(cube: Cube, refresh: () => void): HTMLElement {
  const command = field(
    "Command in the Cube",
    { value: latest.get(cube.name) ?? "", placeholder: "ls -l /etc", required: true },
    'For several steps: sh -c "…", if its image has a shell',
  );
  command.whole.classList.add("all");
  const seconds = field("Seconds at most", { type: "number", min: 1, max: 86400, value: 60, required: true });
  const form = element("form", { class: "fields" }, command.whole, seconds.whole);
  form.addEventListener("submit", (event) => event.preventDefault());
  const run = async () => {
    if (!form.reportValidity()) return;
    const order = {
      order: "runCommand",
      cube: cube.name,
      command: split(command.input.value),
      seconds: seconds.input.value,
    };
    await give(order, `Run a command in ${cube.name}`);
    latest.set(cube.name, command.input.value);
    command.input.defaultValue = command.input.value;
    refresh();
  };
  const end = () =>
    give({ order: "cancelCommand", cube: cube.name }, `End the command in ${cube.name}`).then(refresh);
  form.append(element("div", { class: "all" }, button("Run it", run)));
  return section(
    "Commands",
    element(
      "p",
      { class: "quiet" },
      "For looking around and for repairs. It runs with the rights of the Cube. This needs the role commands.",
    ),
    cube.command ? notice("", "A command is running. ", button("End it", end)) : null,
    cube.state === "running" && !cube.command ? form : null,
    cube.state === "running" ? null : element("p", { class: "quiet" }, "The Cube is not running."),
    record(cube),
  );
}
