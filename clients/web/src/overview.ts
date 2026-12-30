// The first page: how the server and all Cubes are doing.

import { duration, size } from "./format.js";
import { badge, element, notice, section, table } from "./page.js";
import type { Cube, Overview } from "./server.js";
import { hints } from "./updates.js";

const TONES: Record<Cube["state"], string> = {
  running: "good",
  starting: "busy",
  ending: "busy",
  waiting: "warn",
  unclear: "bad",
  ended: "",
  new: "",
};

/** The state of a Cube in one word. */
export function state(cube: Cube): HTMLElement {
  return badge(cube.state === "new" ? "never started" : cube.state, TONES[cube.state]);
}

/** What else is to say about it, in one line. */
export function detail(cube: Cube): string {
  if (cube.state === "running") {
    const parts = [`for ${duration(cube.seconds ?? 0)}`];
    if (cube.memoryMib != null) {
      parts.push(`${size(cube.memoryMib)} of ${size(cube.memoryLimitMib ?? 0)} memory`);
    }
    return parts.join(", ");
  }
  return cube.waiting ?? cube.detail ?? "";
}

/** Warnings that concern the whole server. */
export function warnings({ server }: Overview): Node[] {
  const all: Node[] = [];
  if (server.halted) {
    const text = "No Cube runs until this is solved. Then they start by themselves.";
    all.push(notice("bad", element("strong", {}, `Halted: ${server.halted}.`), ` ${text}`));
  }
  const { level, detail: room } = server.logs;
  if (level !== "fine") {
    const tone = level === "early" ? "warn" : "bad";
    const link = element("a", { href: "#storage" }, "Move the logs to another disk");
    all.push(notice(tone, `The disk with the logs fills up: ${room}. `, link, "."));
  }
  if (server.gatewayProblem) {
    const link = element("a", { href: "#internet" }, "Look at it");
    all.push(notice("bad", `${server.gatewayProblem}. `, link, "."));
  }
  for (const { name, daysLeft, problem } of server.sites) {
    if (problem) {
      const text = `${name} does not work: ${problem}. To try again, restart the Cube ingress.`;
      all.push(notice("bad", text));
      continue;
    }
    if (daysLeft !== null && daysLeft > 14) continue;
    const when = (daysLeft ?? -1) < 0 ? "is missing or has expired" : `expires in ${daysLeft} days`;
    const link = element("a", { href: "#internet" }, "Replace it");
    all.push(notice("warn", `The certificate of ${name} ${when}. `, link, "."));
  }
  if (!server.protected) {
    const text =
      "No security chip is used. After a restored backup, removed accounts and keys are valid again.";
    all.push(notice("warn", text));
  }
  return all;
}

/** The page. */
export function overviewPage(overview: Overview): Node[] {
  const { cubes } = overview.server;
  const sorted = [...cubes].sort((one, other) => one.name.localeCompare(other.name));
  const rows = sorted.map((cube) => [
    element("a", { href: `#cube/${cube.name}`, class: "name" }, cube.name),
    state(cube),
    detail(cube),
  ]);
  return [
    ...warnings(overview),
    ...hints(overview),
    section(
      "Cubes",
      element("a", { href: "#create", class: "button" }, "New Cube"),
      table(["Name", "State", ""], rows, "No Cube has been started here yet."),
    ),
  ];
}
