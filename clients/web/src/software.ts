// Newer versions of Qubefabric itself and of the packages of the system.

import { moment } from "./format.js";
import { type Order, give } from "./orders.js";
import { badge, button, choice, element, extra, facts, notice, section, table } from "./page.js";
import type { Overview, Software } from "./server.js";

type Change = (order: Order, title: string) => () => unknown;

const DAILY: [string, string][] = [
  ["off", "Do not look for them"],
  ["show", "Show them here"],
  ["tell", "Show them, and send an alert"],
];
const PACKAGES: [string, string][] = [...DAILY, ["install", "Install them by themselves"]];

/** What is worth a line on the first page. */
export function news({ server }: Overview): Node[] {
  const { software } = server;
  const link = (place: string) => element("a", { href: `#updates/${place}` }, "Look at it");
  const all: Node[] = [];
  if (software.newer) {
    all.push(notice("", `There is a newer version of Qubefabric of ${software.newer.date}. `, link("software"), "."));
  }
  const security = software.packages.filter((one) => one.security).length;
  if (security) {
    const words = `${security} newer packages of the system solve security problems. `;
    all.push(notice("warn", words, link("packages"), "."));
  }
  if (software.restart) {
    all.push(notice("warn", "The server needs a restart to use what was installed. ", link("maintenance"), "."));
  }
  return all;
}

/** The button that asks for newer versions now. */
function look({ latest }: Software, change: Change): HTMLElement | null {
  const title = "Look for newer versions";
  return latest?.running ? null : button(title, change({ order: "lookForSoftware" }, title), "plain");
}

function latest({ latest }: Software, change: Change): Node | null {
  if (!latest) return null;
  if (latest.running) {
    const end = button("Break off", change({ order: "cancelSoftware" }, "Break off"), "plain");
    return notice("", `Under way: ${latest.about}, ${latest.detail}. `, end);
  }
  if (latest.failure) {
    const title = `${latest.about} has failed`;
    return notice("bad", element("strong", {}, title), element("pre", {}, latest.failure));
  }
  if (!latest.ended) return notice("warn", `${latest.about} was interrupted.`);
  return element("p", { class: "quiet" }, `Latest: ${latest.about}, done on ${moment(latest.ended)}.`);
}

function qubefabric(software: Software, change: Change): HTMLElement {
  const { newer } = software;
  const update =
    newer && !software.latest?.running
      ? button(
          "Update Qubefabric",
          change({ order: "updateQubefabric", commit: newer.commit }, "Update Qubefabric"),
        )
      : null;
  return section(
    "Qubefabric",
    facts([
      ["Installed", software.commit?.slice(0, 10) ?? "built by hand"],
      ["Newer", newer ? `${newer.commit.slice(0, 10)} of ${newer.date}` : "none is known"],
      ["Comes from", software.branch ? `branch ${software.branch}` : null],
    ]),
    software.branch
      ? null
      : notice(
          "",
          "Nobody knows where its source code lies, so it cannot be updated here. Call install.sh once more on the server and choose the update.",
        ),
    newer?.changes.length
      ? element(
          "details",
          {},
          element("summary", {}, "What is new"),
          element("ul", {}, ...newer.changes.map((text) => element("li", {}, text))),
        )
      : null,
    element(
      "div",
      { class: "buttons left" },
      update,
      software.before && !software.latest?.running
        ? button("Return to the version before", change({ order: "returnQubefabric" }, "Return"), "plain")
        : null,
      look(software, change),
    ),
  );
}

function packages(software: Software, change: Change): HTMLElement {
  const rows = software.packages.map((one) => [
    one.name,
    one.from ?? "new",
    one.to,
    one.security ? badge("security", "warn") : "",
  ]);
  return section(
    "Packages of the system",
    software.restart
      ? notice(
          "warn",
          "The server needs a restart to use what was installed. ",
          element("a", { href: "#updates/maintenance" }, "Go there"),
          ".",
        )
      : null,
    rows.length
      ? table(["Package", "Installed", "Newer", ""], rows, "")
      : element("p", { class: "quiet" }, "No newer ones are known."),
    element(
      "div",
      { class: "buttons left" },
      rows.length && !software.latest?.running
        ? button("Install these packages", change({ order: "installPackages" }, "Install packages"))
        : null,
      look(software, change),
    ),
  );
}

function daily({ server }: Overview, change: Change): HTMLElement {
  const { software } = server;
  const own = choice("Newer versions of Qubefabric", DAILY, software.plan.qubefabric);
  const system = choice("Newer packages of the system", PACKAGES, software.plan.packages);
  const plan = () =>
    change(
      {
        order: "setSoftwarePlan",
        qubefabric: own.input.value,
        packages: system.input.value,
      },
      "Every day",
    )();
  const time = server.care.time;
  return section(
    "Software of this server",
    facts([
      ["Looked", software.looked ? moment(software.looked) : "not yet"],
      ["Every day", time ? `at ${time}` : "never, the daily check on the page Images is off"],
      ["Problem", software.failure],
    ]),
    element("div", { class: "buttons left" }, look(software, change)),
    extra("Change what happens every day", "Look at the change", [own.whole, system.whole], plan),
  );
}

/** The pages below the one for updates that are about the software of the server. */
export function software(sub: string, overview: Overview, refresh: () => void): Node[] {
  const { software } = overview.server;
  const change: Change = (order, title) => () => give(order, title).then(refresh);
  const part =
    sub === "software"
      ? qubefabric(software, change)
      : sub === "packages"
        ? packages(software, change)
        : daily(overview, change);
  return [latest(software, change), part].filter((one) => one !== null);
}
