// A Cube whose program is a virtual machine: its settings as a form.

import { area, choice, element, field, notice, section } from "./page.js";
import { LAYOUTS } from "./keyboard.js";
import type { Manifest } from "./manifest.js";
import { data, type Overview } from "./server.js";
import type { Sheet } from "./sheets.js";
import { placeField } from "./space.js";
import type { Template } from "./templates.js";

/** What a manifest says about the machine. */
export interface Machine {
  processors: number;
  memoryMib: number;
  folder: string;
  diskGib: number;
  from?: string | null;
  media?: string | null;
  ports?: string[];
  uefi?: boolean;
  commonDevices?: boolean;
  userData?: string | null;
}

/** Operating systems that are ready to start, and who hands them out. */
const SYSTEMS: Record<string, [string, string[]]> = {
  "Ubuntu 26.04": [
    "https://cloud-images.ubuntu.com/resolute/current/resolute-server-cloudimg-amd64.img",
    ["cloud-images.ubuntu.com"],
  ],
  "Ubuntu 24.04": [
    "https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img",
    ["cloud-images.ubuntu.com"],
  ],
  "Debian 13": [
    "https://cloud.debian.org/images/cloud/trixie/latest/debian-13-genericcloud-amd64.qcow2",
    ["cloud.debian.org", "*.ftp.acc.umu.se"],
  ],
  "AlmaLinux 10": [
    "https://repo.almalinux.org/almalinux/10/cloud/x86_64/images/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2",
    ["repo.almalinux.org"],
  ],
  "Rocky Linux 10": [
    "https://dl.rockylinux.org/pub/rocky/10/images/x86_64/Rocky-10-GenericCloud-Base.latest.x86_64.qcow2",
    ["dl.rockylinux.org"],
  ],
};
const DISK = "a disk from another address";
const DISC = "nothing yet, I install it from a disc";
const SAME = "as the manifest file says";
const FOLDER = "/machine";
/** Ports of addresses that do not name one. */
const PORTS: Record<string, string> = { "http:": "80", "https:": "443" };
/** QEMU needs memory in addition. */
const MORE_MEMORY = 384;

/** The template for a new one. */
export const MACHINE: Template = {
  key: "machine",
  title: "Virtual machine",
  about: "A complete operating system, such as Linux or Windows. The program is QEMU.",
  image: "docker.io/tianon/qemu:native",
  name: "machine",
  manifest: () => ({
    version: 1,
    label: "L1",
    memoryMib: 2048 + MORE_MEMORY,
    cpuPercent: 250,
    processes: 256,
    stopTimeoutSeconds: 120,
    restart: true,
    machine: { processors: 2, memoryMib: 2048, folder: FOLDER, diskGib: 20, ports: ["22"] },
  }),
  notes: ({ server }) => [
    ...(server.virtualization
      ? []
      : [
          "The processor of this server does not help virtual machines. This is common for rented virtual servers. They run nevertheless, but VERY SLOWLY.",
        ]),
    ...(server.kms
      ? []
      : [
          "This server is not connected to a KMS, so there are no volumes yet. The disk is kept in memory and LOST AT EVERY STOP. Good for a try with a very small system, not for anything else.",
        ]),
  ],
};

/** The targets behind an address. Some of them send visitors on to others. */
function targets(address: string | null | undefined): string[] {
  if (!address || !URL.canParse(address)) return [];
  const known = Object.values(SYSTEMS).find(([one]) => one === address);
  const { hostname, port, protocol } = new URL(address);
  const at = port || PORTS[protocol];
  return at ? (known?.[1] ?? [hostname]).map((host) => `${host}:${at}`) : [];
}

/** Whether a permission for one target covers another one. */
function covers(allowed: string, wanted: string): boolean {
  const split = (target: string) => /^(.*?)(?::(\d+))?$/.exec(target) ?? [];
  const [, host = "", port] = split(allowed);
  const [, name = "", at] = split(wanted);
  const named = host === "*" || host === name || (host.startsWith("*.") && name.endsWith(host.slice(1)));
  return named && (!port || port === at);
}

/** What the machine fetches at its next start, but may not reach yet. */
export async function closed(cube: string, isNew: boolean, { machine, writable }: Omit<Manifest, "image">) {
  if (!machine) return [];
  const empty = isNew || writable?.some(({ path }) => path === machine.folder);
  const wanted = [...(empty ? targets(machine.from) : []), ...targets(machine.media)];
  // Others may have allowed something while the form was open.
  const { server } = await data<Overview>({ ask: "overview" });
  const allowed = server.exits.filter((exit) => exit.from === cube).map(({ to }) => to);
  return [...new Set(wanted)].filter((one) => !allowed.some((exit) => covers(exit, one)));
}

/** For cloud-init, JSON is as good as YAML. */
function userData(
  host: string,
  user: string,
  key: string,
  password: string,
  remote: boolean,
  layout: string,
): string {
  const keys = key.split("\n").map((line) => line.trim()).filter(Boolean);
  const data = {
    hostname: host,
    // It is the usual one anyway.
    ...(layout === "us" ? {} : { keyboard: { layout } }),
    users: [
      {
        name: user,
        sudo: "ALL=(ALL) NOPASSWD:ALL",
        shell: "/bin/bash",
        lock_passwd: !password,
        ssh_authorized_keys: keys,
      },
    ],
    ...(password
      ? {
          chpasswd: { expire: true, users: [{ name: user, password, type: "text" }] },
          // These systems only accept keys there, unless somebody decides otherwise.
          ...(remote ? { ssh_pwauth: true } : {}),
        }
      : {}),
  };
  return `#cloud-config\n${JSON.stringify(data, null, 2)}\n`;
}

/** The settings as a form, like those of every other Cube. */
export function machineSettings(
  name: string,
  before: Omit<Manifest, "image">,
  overview: Overview,
) {
  const { server } = overview;
  const present = before.machine as Machine;
  const number = (label: string, value: number, min: number, hint = "") =>
    field(label, { type: "number", value, min, required: true }, hint);
  const processors = number("Processors", present.processors, 1);
  const memory = number("Memory in MiB", present.memoryMib, 64);
  const own = before.volumes?.find(({ path }) => path === present.folder);
  const place = placeField(overview, true, own?.partition);
  const disk = number("Disk in GiB", present.diskGib, 1, "It can grow later, but never gets smaller");
  const ports = field(
    "Ports for others",
    { value: (present.ports ?? []).join(", ") },
    "For example 22, 80, 53/udp. Who may reach them is decided on the page Connections",
  );
  const patience = number("Seconds for shutting down", before.stopTimeoutSeconds, 1);
  const check = (words: string, hint: string, checked = false) => {
    const box = element("input", { type: "checkbox", checked });
    const text = element("span", {}, words, element("span", { class: "hint" }, hint));
    return { box, whole: element("label", { class: "check all" }, box, text) };
  };
  const uefi = check("UEFI and a security chip", "Windows 11 needs them", present.uefi);
  const common = check(
    "Common devices",
    "For Windows, which does not know the faster ones without further drivers",
    present.commonDevices,
  );
  const media = field(
    "Address of a disc",
    { type: "url", value: present.media ?? "", placeholder: "https://example.org/install.iso" },
    "It is inserted at every start. The disk goes first if it contains a system",
  );
  const from = field("Address of a disk", { type: "url", value: present.from ?? "" }, "Its format is qcow2 or raw");

  // Only the first start needs all of this.
  const described = Boolean(present.from || present.media || present.userData);
  const system = choice(
    "Operating system",
    [...(described ? [SAME] : []), ...Object.keys(SYSTEMS), DISK, DISC].map((one): [string, string] => [one, one]),
    described ? SAME : (Object.keys(SYSTEMS)[0] ?? ""),
  );
  const user = field("Your user there", { value: "admin", required: true }, "May do everything there with sudo");
  const key = area("Your public SSH key", 3, "ssh-ed25519 AAAA…", "One per line");
  key.input.required = false;
  const password = field(
    "First password",
    {},
    "For signing in at its screen. It has to be changed then, because everybody here can read it",
  );
  const remote = check(
    "Accept the password over SSH as well",
    "Otherwise SSH only accepts your key. With an open port, everybody on the internet can try passwords",
  );
  const keyboard = choice(
    "Keyboard in the machine",
    Object.entries(LAYOUTS).map(([key, { name }]): [string, string] => [key, name]),
    "us",
    "English works with every keyboard of yours, because its screen here translates your keys. Choose another one for characters such as ä or é",
  );
  // Otherwise somebody would only notice it in front of the running machine.
  const entrance = () => {
    // Only these systems certainly get their user from here.
    const ours = system.input.value in SYSTEMS;
    const closed = ours && !key.input.value.trim() && !password.input.value;
    key.input.setCustomValidity(closed ? "Without a key or a first password, nobody gets into the machine" : "");
  };
  for (const { input } of [key, password]) {
    for (const event of ["input", "change"]) input.addEventListener(event, entrance);
  }
  const source = (): string | null => {
    const chosen = system.input.value;
    if (chosen === SAME) return present.from ?? null;
    return SYSTEMS[chosen]?.[0] ?? (chosen === DISK ? from.input.value.trim() : null);
  };
  const way = element("div", { class: "all" });
  const change = () => {
    const choice = system.input.value;
    from.whole.hidden = choice !== DISK;
    from.input.required = choice === DISK;
    media.input.required = choice === DISC;
    const ready = choice !== DISC && choice !== SAME;
    for (const one of [user, key, password, keyboard, remote]) one.whole.hidden = !ready;
    entrance();
    user.input.required = ready;
    const places = [...targets(source()), ...targets(media.input.value)].join(" and ");
    const words =
      `The machine fetches this itself from ${places}. Before the start, you are asked to ` +
      "allow that, unless it is allowed already. You can withdraw it afterwards on the page Egress.";
    way.replaceChildren(...(places ? [notice("", words)] : []));
  };
  const isNew = name === "";
  if (isNew) {
    for (const one of [system, from, media]) one.input.addEventListener("change", change);
    change();
  }

  const values = (): Omit<Manifest, "image"> => {
    const chosen = system.input.value;
    const host = document.querySelector<HTMLInputElement>("form.calm input")?.value.trim() || "machine";
    const first = {
      from: source(),
      userData:
        chosen === DISC
          ? null
          : userData(
              host,
              user.input.value.trim(),
              key.input.value,
              password.input.value,
              remote.box.checked,
              keyboard.input.value,
            ),
    };
    const gib = disk.input.valueAsNumber;
    const count = processors.input.valueAsNumber;
    const kept = before.volumes ?? [];
    const own = { path: present.folder, sizeMib: Math.ceil(gib * 1024 * 1.08) + 256 };
    const at = place.value();
    const more = server.kms || kept.length > 0 ? 0 : own.sizeMib;
    const others = kept.filter(({ path }) => path !== own.path);
    return {
      ...before,
      machine: {
        processors: count,
        memoryMib: memory.input.valueAsNumber,
        folder: present.folder,
        diskGib: gib,
        ...(isNew && chosen !== SAME ? first : { from: present.from, userData: present.userData }),
        media: media.input.value.trim() || null,
        ports: ports.input.value.split(",").map((one) => one.trim()).filter(Boolean),
        uefi: uefi.box.checked,
        commonDevices: common.box.checked,
      },
      memoryMib: memory.input.valueAsNumber + MORE_MEMORY + more,
      // QEMU itself needs some time as well.
      cpuPercent: count * 100 + 50,
      stopTimeoutSeconds: patience.input.valueAsNumber,
      ...(more > 0
        ? { writable: [own], volumes: others }
        : { writable: [], volumes: [...others, { name: "disk", ...own, ...at }] }),
    };
  };
  const fields = (...all: HTMLElement[]) => element("div", { class: "fields" }, ...all);
  return {
    sheets: [
      [
        "Operating system",
        [
          isNew
            ? section(
                "Operating system",
                fields(system.whole, from.whole, media.whole, user.whole, password.whole, key.whole, keyboard.whole, remote.whole, way),
              )
            : section(
                "Operating system",
                element("p", { class: "quiet" }, "It is on its disk already, and not changed from here."),
                fields(media.whole),
              ),
        ],
      ],
      [
        "Machine",
        [
          section(
            "Machine",
            fields(processors.whole, memory.whole, disk.whole, place.whole, ports.whole, patience.whole, uefi.whole, common.whole),
          ),
        ],
      ],
    ] satisfies Sheet[],
    values,
  };
}
