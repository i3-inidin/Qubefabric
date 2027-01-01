// Cubes that belong to another one and work on its volumes.

import { chooser } from "./choice.js";
import { element, field, section } from "./page.js";
import { fields, type Row, rows } from "./rows.js";
import type { Overview } from "./server.js";
import type { Template } from "./templates.js";

/** To which Cube an extension belongs, and what they share. */
export interface Extends {
  cube: string;
  volumes: { name: string; path: string; writable: boolean }[];
}

type Shared = Extends["volumes"][number] & { cube: string };

/** Name and volume in one line, as people choose them. */
const both = (cube: string, name: string) => `${cube} / ${name}`;

function shared(known: string[], before?: Shared): Row<Shared> {
  const present = before && both(before.cube, before.name);
  const names = present && !known.includes(present) ? [present, ...known] : known;
  const volume = chooser("Volume", names);
  if (present) volume.input.value = present;
  const path = field("Folder in this Cube", {
    value: before?.path ?? "",
    placeholder: "/shared",
    required: true,
  });
  const change = element("input", { type: "checkbox", checked: before?.writable ?? false });
  const words = element("span", {}, "It may change the files");
  return {
    whole: fields(volume.whole, path.whole, element("label", { class: "check" }, change, words)),
    value: () => {
      const [cube = "", name = ""] = volume.input.value.split(" / ");
      return { cube, name, path: path.input.value.trim(), writable: change.checked };
    },
  };
}

/** The part of the settings about it. */
export function extension(name: string, before: Extends | null | undefined, { server }: Overview) {
  const known = server.volumes
    .filter(({ cube }) => cube !== name)
    .map((volume) => both(volume.cube, volume.name));
  const present = before?.volumes.map((one) => ({ cube: before.cube, ...one })) ?? [];
  const list = rows("Share a volume of another Cube", present, (one?: Shared) => shared(known, one));
  const about =
    "With this, the Cube becomes an extension of another one, for example a virus scanner. " +
    "It reads the same files, starts after the other Cube and ends with it.";
  const whole =
    known.length + present.length > 0
      ? section("Extension", element("p", { class: "quiet" }, about), list.whole)
      : null;
  const value = (): { extends?: Extends } => {
    const all = list.values();
    const owner = all[0]?.cube;
    if (owner === undefined) return {};
    if (all.some(({ cube }) => cube !== owner)) {
      throw new Error("An extension belongs to one Cube. Choose volumes of the same one.");
    }
    const volumes = all.map(({ cube: _, ...volume }) => volume);
    return { extends: { cube: owner, volumes } };
  };
  return { whole, value };
}

const DATABASE = "/var/lib/clamav";
const SETTINGS = "/etc/scanner.conf";

/** Looks for viruses in a volume, every night. */
export const SCANNER: Template = {
  key: "scanner",
  title: "Virus scanner",
  about: "Looks through the volume of another Cube every night. The program is ClamAV.",
  image: "docker.io/clamav/clamav:stable",
  name: "scanner",
  manifest: ({ server }) => {
    const [first] = server.volumes;
    const shared = first && { name: first.name, path: "/scan", writable: false };
    return {
      version: 1,
      label: "L1",
      // The signatures lie in memory twice while it looks.
      memoryMib: 4096,
      cpuPercent: 100,
      processes: 64,
      stopTimeoutSeconds: 10,
      restart: false,
      command: [
        "/bin/sh",
        "-c",
        `freshclam --stdout --config-file=${SETTINGS} && ` +
          `exec clamscan --recursive --infected --stdout --database=${DATABASE} /scan`,
      ],
      files: [
        {
          path: SETTINGS,
          content: `DatabaseDirectory ${DATABASE}\nDatabaseMirror database.clamav.net\n`,
        },
      ],
      writable: [
        { path: DATABASE, sizeMib: 1536 },
        { path: "/tmp", sizeMib: 256 },
      ],
      schedule: { at: ["03:00"] },
      ...(first && shared ? { extends: { cube: first.cube, volumes: [shared] } } : {}),
    };
  },
  notes: ({ server }) => [
    server.volumes.length > 0
      ? "Choose below, under Extension, whose files it looks through."
      : "No Cube of this server has a volume yet, so there is nothing to look through.",
    "Allow it on the page Egress to reach database.clamav.net:443. It fetches the latest " +
      "signatures before every run.",
    "If it finds something, its run counts as failed. Its output names the files, and you are " +
      "told if you have set up alerts. It does not change or delete anything.",
  ],
};
