// Backups: when they are made, and how to bring something back.

import { moment, size } from "./format.js";
import { give } from "./orders.js";
import { button, element, extra, facts, field, notice, section, table, tell } from "./page.js";
import { type Export, exportsSection } from "./exports.js";
import { rootNote } from "./root.js";
import { data, type Overview } from "./server.js";

/** One backup in the folder. */
interface Entry {
  name: string;
  begun: number;
  host: string;
  cubes: string[];
  filledMib: number;
  /** Whether secrets and private keys are in it. */
  private: boolean;
}

/** What is under way, or how it ended. */
function latest({ server }: Overview, refresh: () => void): HTMLElement | null {
  const { latest } = server.backup;
  if (!latest) return null;
  const title = element("strong", {}, latest.about[0]?.toUpperCase() + latest.about.slice(1));
  if (latest.running) {
    const cancel = () => give({ order: "cancelBackup" }, "End it").then(refresh);
    return notice(
      "",
      title,
      element("pre", {}, latest.detail),
      button("End it", cancel, "plain"),
    );
  }
  if (latest.failure || !latest.ended) {
    return notice("bad", title, element("pre", {}, latest.failure ?? "It was interrupted."));
  }
  return notice("good", title, element("p", {}, `Done on ${moment(latest.ended)}: ${latest.detail}`));
}

function plan(overview: Overview, refresh: () => void): HTMLElement {
  const { plan, keys } = overview.server.backup;
  const root = `${overview.server.storage}/`;
  const present = plan?.folder.startsWith(root) ? plan.folder.slice(root.length) : plan?.folder;
  const folder = field(
    "Name of the folder",
    { required: true, value: present ?? "backups" },
    `It is created in ${overview.server.storage} if it is missing`,
  );
  const time = field(
    "Every day at",
    {
      required: true,
      pattern: "[0-2][0-9]:[0-5][0-9](,[0-2][0-9]:[0-5][0-9])*",
      title: "For example 02:30 or 02:30,14:30",
      value: plan?.time ?? "02:30",
    },
    "Several times like this: 02:30,14:30",
  );
  const kept = field("Keep the latest", {
    type: "number",
    min: 1,
    max: 366,
    required: true,
    value: plan?.kept ?? 14,
  });
  const weeks = field(
    "And the last one of so many weeks",
    { type: "number", min: 0, max: 520, required: true, value: plan?.weeks ?? 0 },
    "0 for none",
  );
  const months = field(
    "And the last one of so many months",
    { type: "number", min: 0, max: 120, required: true, value: plan?.months ?? 0 },
    "0 for none",
  );
  const send = () =>
    give(
      {
        order: "setBackup",
        folder: folder.input.value.trim(),
        time: time.input.value.trim(),
        kept: kept.input.value,
        weeks: weeks.input.value,
        months: months.input.value,
      },
      "Daily backup",
    ).then(refresh);
  const inputs = [folder.whole, time.whole, kept.whole, weeks.whole, months.whole];
  const hint = keys
    ? null
    : element(
        "p",
        { class: "hint" },
        "This server is not connected to a KMS. Secrets and private keys of websites are left " +
          "out, because they could not be encrypted.",
      );
  if (!plan) {
    const form = element("form", { class: "fields" }, ...inputs);
    form.addEventListener("submit", (event) => event.preventDefault());
    return section(
      "Daily backup",
      element("p", { class: "quiet" }, "No backups are made yet."),
      form,
      element(
        "div",
        { class: "buttons left" },
        button("Look at what will happen", () => (form.reportValidity() ? send() : undefined)),
      ),
      hint,
    );
  }
  const now = () => give({ order: "backUp" }, "Back up now").then(refresh);
  const off = () => give({ order: "clearBackup" }, "End the daily backup").then(refresh);
  return section(
    "Daily backup",
    facts([
      ["Folder", element("code", {}, plan.folder)],
      ["Every day at", plan.time.replaceAll(",", " and ")],
      [
        "Kept",
        `the latest ${plan.kept}` +
          (plan.weeks ? `, the last one of each of ${plan.weeks} weeks` : "") +
          (plan.months ? `, the last one of each of ${plan.months} months` : ""),
      ],
    ]),
    element(
      "div",
      { class: "buttons left" },
      button("Back up now", now),
      button("No more backups", off, "danger"),
    ),
    hint,
    extra("Change it", "Look at what will happen", inputs, send),
  );
}

function row(entry: Entry, refresh: () => void): Node[] {
  const which = element(
    "select",
    { "aria-label": `What to bring back from ${moment(entry.begun)}` },
    element("option", { value: "" }, "everything that is missing"),
    ...entry.cubes.map((cube) => element("option", { value: cube }, `cube ${cube}`)),
  );
  const back = () =>
    give({ order: "restore", backup: entry.name, cube: which.value || null }, "Bring back").then(
      refresh,
    );
  // Next to the present one, so that nothing is lost by looking.
  const attempt = () => {
    const cube = which.value || entry.cubes[0];
    if (!cube) return;
    const order = { order: "tryBackup", backup: entry.name, cube, name: `${cube}-trial` };
    return give(order, `Try out ${cube}`).then(refresh);
  };
  const buttons = element(
    "div",
    { class: "buttons left" },
    which,
    button("Bring back", back, "plain"),
    entry.cubes.length ? button("Try out", attempt, "plain") : null,
  );
  return [
    element("span", {}, moment(entry.begun)),
    element("span", {}, entry.host),
    element("span", {}, entry.cubes.join(", ") || "none"),
    element(
      "span",
      {},
      size(entry.filledMib),
      ...(entry.private ? [] : [element("br"), "without secrets"]),
    ),
    buttons,
  ];
}

/** What the folder of the backups contains. The other disk may be slow, so it comes later. */
function inside(sub: string, overview: Overview, refresh: () => void): HTMLElement {
  const list = element("div", {}, element("p", { class: "quiet" }, "Looking into the folder …"));
  const elsewhere = element("div", {}, element("p", { class: "quiet" }, "Looking into the folder …"));
  if (overview.server.storage) {
    data<{ all: Entry[]; problem: string | null; exports: Export[] }>({ ask: "backupList" })
      .then(({ all, problem, exports }) => {
        elsewhere.replaceChildren(exportsSection(exports, overview, refresh));
        const rows = all.map((entry) => row(entry, refresh));
        const heads = ["Made", "Server", "Cubes", "In volumes", ""];
        list.replaceChildren(
          problem
            ? notice("bad", problem)
            : table(heads, rows, "There is no backup in this folder yet."),
        );
      })
      .catch(tell);
  }
  if (sub === "transfer") return elsewhere;
  return section(
    "Bring something back",
    element(
      "p",
      { class: "quiet" },
      "A Cube comes back with its settings, image, volumes, secrets and permissions. " +
        "Stop it first if it still runs. Try out starts it next to the present one, " +
        "under a name of its own and without connections.",
    ),
    list,
  );
}

/** One of its pages. */
export function backupsPage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const { backup, storage } = overview.server;
  const ready = sub === "transfer" ? storage : backup.plan;
  const missing = section(
    sub === "transfer" ? "Take a Cube to another server" : "Bring something back",
    element("p", { class: "quiet" }, "There is no folder for backups yet. Set up the daily backup first."),
    element("div", { class: "buttons left" }, element("a", { href: "#backups", class: "button" }, "Set it up")),
  );
  return [
    element("h1", {}, "Backups"),
    latest(overview, refresh),
    ...(!sub ? [plan(overview, refresh), rootNote()] : [ready ? inside(sub, overview, refresh) : missing]),
  ].filter((part): part is HTMLElement => part !== null);
}
