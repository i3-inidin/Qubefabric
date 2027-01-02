// Partitions: creating and changing them, and what they are used for.

import { size } from "./format.js";
import { give, type Order } from "./orders.js";
import { badge, button, choice, element, field, notice, section, table } from "./page.js";
import { intend, type Partition, type Space, withSpace } from "./space.js";

/** What a partition can be used for, and the order for it. */
const USES: Record<string, [string, (name: string, folder: string) => Order]> = {
  cubes: ["New volumes of Cubes", (partition) => ({ order: "usePartition", purpose: "cubes", partition })],
  machines: [
    "New volumes of virtual machines",
    (partition) => ({ order: "usePartition", purpose: "machines", partition }),
  ],
  backups: ["Backups", (partition) => ({ order: "usePartition", purpose: "backups", partition })],
  logs: ["Logs", (_, folder) => ({ order: "moveLogs", to: `${folder}/logs` })],
};
const S3 = "s3";

const quiet = (words: string) => element("p", { class: "quiet" }, words);

function state(one: Partition): Node {
  if (!one.open) return badge("not there", "bad");
  if (one.trouble) return badge(one.mirrored ? "one disk failed" : "damaged", "bad");
  if (one.percent !== null && one.percent < 100) return badge(`copying, ${one.percent} %`, "warn");
  return badge("good", "good");
}

/** A field for a size in GiB. The server counts in MiB. */
function gib(label: string, mib: number, most: number) {
  const input = field(
    label,
    { type: "number", min: 0.25, step: 0.01, max: Math.floor(most / 10.24) / 100, required: true },
    `At most ${size(most)}`,
  );
  if (mib > 0) input.input.value = String(Math.floor(mib / 10.24) / 100);
  return { ...input, mib: () => String(Math.round(input.input.valueAsNumber * 1024)) };
}

function change(one: Partition, { space }: Space, refresh: () => void, slot: HTMLElement): HTMLElement {
  const order = (name: string, title: string) => () =>
    give({ order: name, name: one.name }, `${title} ${one.name}`).then(refresh);
  const grow = () => {
    const pieces = space?.pieces.filter(({ disk }) => one.disks.includes(disk)) ?? [];
    const more = one.mirrored ? Math.min(...pieces.map(({ freeMib }) => freeMib)) : (space?.freeMib ?? 0);
    const input = gib("New size in GiB", 0, one.sizeMib + Math.max(more, 0));
    input.input.min = String(Math.ceil(one.sizeMib / 10.24) / 100);
    const form = element("form", { class: "fields" }, input.whole);
    const send = button("Enlarge it", async () => {
      if (!form.reportValidity()) return;
      const wanted = { order: "growPartition", name: one.name, size: input.mib() };
      await give(wanted, `Enlarge ${one.name}`).then(refresh);
    });
    form.addEventListener("submit", (event) => event.preventDefault());
    form.append(element("div", { class: "all" }, send));
    slot.replaceChildren(section(`Enlarge ${one.name}`, form));
    input.input.focus();
  };
  const second = space?.pieces.some(({ disk, freeMib }) => !one.disks.includes(disk) && freeMib > one.sizeMib);
  return element(
    "div",
    { class: "buttons left" },
    (space?.freeMib ?? 0) > 0 ? button("Enlarge", grow, "plain") : null,
    !one.mirrored && second ? button("Mirror", order("mirrorPartition", "Mirror"), "plain") : null,
    one.mirrored && one.trouble ? button("Repair", order("repairPartition", "Repair"), "plain") : null,
    button("Delete", order("deletePartition", "Delete"), "danger"),
  );
}

/** Where a new partition can lie. */
function places({ space }: Space): { label: string; disks: string[]; mirror: boolean; most: number }[] {
  const pieces = space?.pieces ?? [];
  const disks = [...new Set(pieces.map(({ disk }) => disk))];
  const room = (disk: string) => pieces.filter((piece) => piece.disk === disk).map(({ freeMib }) => freeMib);
  const all = [];
  if (disks.length > 1) {
    const largest = disks.map((disk) => Math.max(...room(disk))).sort((one, other) => other - one);
    // Each side needs a bit for itself.
    const most = (largest[1] ?? 0) - 4;
    all.push({ label: "On two disks at once. If one fails, nothing is lost", disks: [], mirror: true, most });
  }
  for (const disk of disks) {
    const most = room(disk).reduce((sum, mib) => sum + mib, 0);
    all.push({ label: `On the disk ${disk}`, disks: [disk], mirror: false, most });
  }
  return all.filter(({ most }) => most >= 256);
}

function creation(all: Space, refresh: () => void): HTMLElement {
  const options = places(all);
  if (options.length === 0) {
    return section(
      "Create a partition",
      quiet(all.space ? "All of the space is divided." : "There is no space for partitions yet."),
      element("a", { href: "#storage/disks", class: "button" }, "Look at the disks"),
    );
  }
  const name = field("Name", { required: true, placeholder: "data", pattern: "[a-z0-9]([a-z0-9\\-]*[a-z0-9])?" });
  const where = choice("Where", options.map(({ label }, place) => [String(place), label]), "0");
  const input = gib("Size in GiB", 0, options[0]?.most ?? 0);
  const use = choice(
    "Use it for",
    [
      ["", "Decide that later"],
      ...Object.entries(USES).map(([key, [label]]): [string, string] => [key, label]),
      [S3, "S3 storage"],
    ],
    "",
  );
  const chosen = () => options[Number(where.input.value)];
  where.input.addEventListener("change", () => {
    const most = chosen()?.most ?? 0;
    input.input.max = String(Math.floor(most / 10.24) / 100);
    const hint = input.whole.querySelector(".hint");
    if (hint) hint.textContent = `At most ${size(most)}`;
  });
  const send = button("Create it", async () => {
    const place = chosen();
    if (!form.reportValidity() || !place) return;
    const called = name.input.value.trim();
    const order = { order: "createPartition", name: called, size: input.mib(), disks: place.disks, mirror: place.mirror };
    if (!(await give(order, `Create ${called}`))) return;
    const next = USES[use.input.value];
    if (next) await give(next[1](called, `/mnt/qubefabric/${called}`), `${next[0]} on ${called}`);
    if (use.input.value === S3) {
      intend(called, Number(input.mib()));
      location.hash = "template/s3";
      return;
    }
    refresh();
  });
  const form = element(
    "form",
    { class: "fields" },
    name.whole,
    input.whole,
    where.whole,
    use.whole,
    element("div", { class: "all" }, send),
  );
  form.addEventListener("submit", (event) => event.preventDefault());
  return section("Create a partition", form);
}

/** All partitions. */
export function partitionsPart(refresh: () => void): HTMLElement {
  return withSpace((all) => {
    const { space, partitions } = all;
    const slot = element("div", {});
    const rows = partitions.map((one) => [
      element("span", { class: "name" }, one.name),
      one.freeMib === null ? size(one.sizeMib) : `${size(one.freeMib)} of ${size(one.sizeMib)} free`,
      `${one.mirrored ? "mirrored on " : ""}${one.disks.join(" and ")}`,
      one.uses.join(", ") || "nothing yet",
      state(one),
      change(one, all, refresh, slot),
    ]);
    const room = space && `${size(space.freeMib)} of ${size(space.sizeMib)} are not divided yet.`;
    const heads = ["Name", "Room", "Disks", "Used for", "State", ""];
    return [
      section(
        "Partitions",
        room ? quiet(room) : null,
        table(heads, rows, "There are no partitions. Everything lies on the disk of the server itself."),
      ),
      slot,
      creation(all, refresh),
    ];
  });
}

/** What goes where. */
export function usePart(refresh: () => void): HTMLElement {
  return withSpace((all) => {
    const names = all.partitions.filter(({ open }) => open).map(({ name }) => name);
    const rows = Object.entries(USES).map(([key, [label, order]]) => {
      const now = { ...all }[key as "cubes" | "machines" | "backups" | "logs"];
      const input = element(
        "select",
        { "aria-label": label },
        ...(key === "logs" && now ? [] : [element("option", { value: "" }, "The disk of the server itself")]),
        ...names.map((name) => element("option", {}, name)),
      );
      input.value = now ?? "";
      const send = button("Change", async () => {
        if (input.value === (now ?? "")) return;
        await give(order(input.value, `/mnt/qubefabric/${input.value}`), label).then(refresh);
      }, "plain");
      return [label, now ?? "the disk of the server itself", input, names.length ? send : null];
    });
    return [
      section(
        "What goes where",
        quiet("Volumes that are there already stay where they are. The page Volumes moves them."),
        table(["What", "Now on", "From now on", ""], rows, ""),
      ),
      ...(names.length ? [] : [notice("", "There are no partitions yet. The page Partitions creates them.")]),
      section(
        "S3 storage",
        quiet(
          "Programs that speak S3 store their files in a Cube with RustFS. Its volume lies on a partition of your choice.",
        ),
        element("a", { href: "#template/s3", class: "button plain" }, "Set up S3 storage"),
      ),
    ];
  });
}
