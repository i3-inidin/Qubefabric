// Backups: when they are made, and how to bring something back.

import { moment, size } from "./format.js";
import { give } from "./orders.js";
import { button, element, extra, facts, field, notice, section, table, tell } from "./page.js";
import { rootFolder } from "./root.js";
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
  const time = field("Every day at", { type: "time", required: true, value: plan?.time ?? "02:30" });
  const kept = field("Keep the latest", {
    type: "number",
    min: 1,
    max: 366,
    required: true,
    value: plan?.kept ?? 14,
  });
  const send = () =>
    give(
      {
        order: "setBackup",
        folder: folder.input.value.trim(),
        time: time.input.value.slice(0, 5),
        kept: kept.input.value,
      },
      "Daily backup",
    ).then(refresh);
  const inputs = [folder.whole, time.whole, kept.whole];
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
      ["Every day at", plan.time],
      ["Kept", `the latest ${plan.kept}`],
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
    element("div", { class: "buttons left" }, which, button("Bring back", back, "plain")),
  ];
}

/** The page. */
export function backupsPage(overview: Overview, refresh: () => void): Node[] {
  const now = latest(overview, refresh);
  const list = element("div", {}, element("p", { class: "quiet" }, "Looking into the folder …"));
  // The other disk may be slow, and the rest of the page does not need it.
  if (overview.server.backup.plan) {
    data<{ all: Entry[]; problem: string | null }>({ ask: "backupList" })
      .then(({ all, problem }) => {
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
  return [
    element("h1", {}, "Backups"),
    ...(now ? [now] : []),
    plan(overview, refresh),
    section("Where backups and logs go", rootFolder(refresh)),
    ...(overview.server.backup.plan
      ? [
          section(
            "Bring something back",
            element(
              "p",
              { class: "quiet" },
              "A Cube comes back with its settings, image, volumes, secrets and permissions. " +
                "Stop it first if it still runs.",
            ),
            list,
          ),
        ]
      : []),
  ];
}
