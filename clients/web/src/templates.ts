// Ready-made settings for Cubes that many people need, and the way from the name
// of an image to a running Cube.

import { SCANNER } from "./extension.js";
import { short } from "./format.js";
import { type Icon, icon } from "./icons.js";
import { latest } from "./images.js";
import { MACHINE } from "./machine.js";
import type { Manifest } from "./manifest.js";
import { give } from "./orders.js";
import { badge, button, element, field, section } from "./page.js";
import type { FetchedImage, Overview } from "./server.js";

/** A template. */
export interface Template {
  /** Its name in the address of the page. */
  key: string;
  title: string;
  about: string;
  /** Name of the image to fetch. */
  image: string;
  /** Only this very version counts. */
  exact?: boolean;
  /** Suggested name of the Cube. */
  name: string;
  /** Everything but the image. It may depend on the server. */
  manifest: (overview: Overview) => Omit<Manifest, "image">;
  /** What a person should know before the start. */
  notes: (overview: Overview) => string[];
}

const COMMON = {
  version: 1,
  label: "L1",
  cpuPercent: 100,
  stopTimeoutSeconds: 30,
  restart: true,
};

/** The Cube that receives the visitors of websites. */
export const INGRESS: Template = {
  key: "ingress",
  title: "Ingress",
  about: "Receives the visitors of all websites. The program is Envoy.",
  image: "docker.io/envoyproxy/envoy:distroless-v1.39-latest",
  name: "ingress",
  manifest: () => ({ ...COMMON, memoryMib: 256, cpuPercent: 200, processes: 64 }),
  notes: () => ["Names, certificates and the way to the pages are set by Qubefabric."],
};

/** All others. */
export const TEMPLATES: Template[] = [
  {
    key: "website",
    title: "Web server",
    about: "nginx without root rights. It shows its start page, until you use an image with your pages.",
    image: "docker.io/nginxinc/nginx-unprivileged:stable-alpine",
    name: "web",
    manifest: () => ({
      ...COMMON,
      memoryMib: 128,
      processes: 128,
      writable: [{ path: "/tmp", sizeMib: 32 }],
    }),
    notes: () => [
      "It listens on port 8080. To show it to the world, publish a website on the page Ingress.",
    ],
  },
  {
    key: "database",
    title: "PostgreSQL",
    about: "A database for other Cubes.",
    image: "docker.io/library/postgres:18-alpine",
    name: "db",
    manifest: ({ server }) => {
      const data = { path: "/var/lib/postgresql", sizeMib: server.kms ? 2048 : 256 };
      const run = { path: "/var/run/postgresql", sizeMib: 1 };
      return {
        ...COMMON,
        user: "postgres",
        memoryMib: 512,
        processes: 128,
        environment: { POSTGRES_PASSWORD_FILE: "/run/secrets/db-password" },
        secrets: [{ name: "db-password" }],
        writable: server.kms ? [run] : [run, data],
        volumes: server.kms ? [{ name: "data", ...data }] : [],
      };
    },
    notes: ({ server }) => [
      ...(server.secrets.some(({ name }) => name === "db-password")
        ? []
        : ["Store its password first, below under Secrets, with the name db-password."]),
      server.kms
        ? "Its data is kept in an encrypted volume."
        : "This server is not connected to a KMS, so there are no volumes yet. ITS DATA IS LOST " +
          "AT EVERY STOP. Good for a try, not for anything else.",
      "It listens on port 5432. Allow the Cubes that need it on the page Connections.",
    ],
  },
  {
    key: "tool",
    title: "Tool box",
    about: "BusyBox, which waits and does nothing. Good for trying connections and limits.",
    image: "docker.io/library/busybox:stable",
    name: "tool",
    manifest: () => ({
      ...COMMON,
      memoryMib: 64,
      processes: 32,
      stopTimeoutSeconds: 5,
      command: ["/bin/sh", "-c", "trap 'exit 0' TERM; echo ready; while :; do sleep 1; done"],
    }),
    notes: () => ["Change the command to let it do something."],
  },
  SCANNER,
  MACHINE,
];

/** Finds a template by its key. */
export function template(key: string): Template | undefined {
  return [INGRESS, ...TEMPLATES].find((one) => one.key === key);
}

/** The name of an image without registry, version and digest. */
function plain(name: string): string {
  const [path = ""] = name.split("@");
  const parts = path.replace(/:[^/:]*$/, "").split("/");
  if (parts.length > 1 && /[.:]|^localhost$/.test(parts[0] ?? "")) parts.shift();
  return parts.join("/");
}

/** The complete name of an image, as the server writes it. */
export function whole(name: string): string {
  const [path = "", digest] = name.trim().replace(/^docker:\/\//, "").split("@");
  const [first = "", ...others] = path.split("/");
  const named = others.length > 0 && /[.:]|^localhost$/.test(first);
  const registry = named ? first : "docker.io";
  let rest = named ? others.join("/") : path;
  if (registry === "docker.io" && !rest.includes("/")) rest = `library/${rest}`;
  const tagged = rest.includes(":");
  if (digest) return `${registry}/${rest.replace(/:latest$/, "")}@${digest}`;
  return `${registry}/${rest}${tagged ? "" : ":latest"}`;
}

/** The latest image for a template that is on this server, best an accepted one. */
export function matching({ image, exact }: Template, { server }: Overview): FetchedImage | undefined {
  if (exact) return server.images.find(({ name }) => name === whole(image));
  const all = server.images.filter(({ name }) => plain(name) === plain(image));
  return all.find(({ accepted }) => accepted) ?? all[0];
}

function step(number: number, title: string, state: "done" | "now" | "later", ...content: (Node | null)[]) {
  const tone = { done: "good", now: "busy", later: "" }[state];
  const word = { done: "done", now: "next", later: "later" }[state];
  return element(
    "li",
    { class: state },
    element("div", { class: "title" }, element("strong", {}, `${number}. ${title}`), badge(word, tone)),
    ...content,
  );
}

/**
 * Leads to an accepted image, one step after the other. `last` is what follows then.
 */
export function steps(
  one: Template,
  overview: Overview,
  refresh: () => void,
  last: { title: string; content: (image: FetchedImage) => Node },
): HTMLElement {
  const image = matching(one, overview);
  const under = latest(overview, refresh);
  const fetching = Boolean(overview.server.fetch?.running);
  const name = field("Name of the image", { required: true, value: one.image }, "With its version");
  const fetch = async () => {
    if (!name.input.reportValidity()) return;
    const order = {
      order: "fetchImage",
      name: name.input.value.trim(),
      account: "",
      secret: "",
      offline: false,
    };
    if (await give(order, "Fetch an image")) {
      name.input.defaultValue = name.input.value;
      refresh();
    }
  };
  const accept = () =>
    give({ order: "acceptImage", image: image?.image }, "Accept an image").then(refresh);
  const known = image && element("p", { class: "quiet" }, `${image.name}, ${short(image.image)}`);
  const all = [
    image
      ? step(1, "Fetch the image", "done", known ?? null)
      : step(
          1,
          "Fetch the image",
          "now",
          under,
          fetching ? null : element("div", { class: "fields" }, name.whole),
          fetching ? null : element("div", { class: "buttons left" }, button("Fetch it", fetch)),
        ),
    image?.accepted
      ? step(2, "Look at it and accept it", "done")
      : step(
          2,
          "Look at it and accept it",
          image ? "now" : "later",
          image
            ? element("div", { class: "buttons left" }, button("Look and accept", accept))
            : null,
        ),
    step(
      3,
      last.title,
      image?.accepted ? "now" : "later",
      image?.accepted ? last.content(image) : null,
    ),
  ];
  return element("ol", { class: "steps" }, ...all);
}

/** The page on which a new Cube begins. */
export function templatesPage(
  overview: Overview,
  docker: HTMLElement,
  programs: HTMLElement | null,
): Node[] {
  const symbols: Record<string, Icon> = {
    website: "world", database: "Storage", tool: "terminal", scanner: "Firewall", machine: "vm", ingress: "Ingress",
  };
  const card = ({ key, title, about }: Pick<Template, "key" | "title" | "about">, href = `#template/${key}`) =>
    element(
      "a",
      { href, class: "card" },
      icon(symbols[key] ?? "cube"),
      element("strong", {}, title),
      element("span", { class: "quiet" }, about),
    );
  const ingress = overview.server.cubes.some(({ name }) => name === INGRESS.name);
  return [
    element("h1", {}, "New Cube"),
    section(
      "Begin with a template",
      element(
        "p",
        { class: "quiet" },
        "The settings are filled in already. You can change all of them before the start.",
      ),
      element(
        "div",
        { class: "cards" },
        ...TEMPLATES.map((one) => card(one)),
        ingress ? null : card(INGRESS, "#ingress"),
      ),
    ),
    docker,
    ...(programs ? [programs] : []),
    section(
      "Begin with an image of your own",
      element(
        "p",
        { class: "quiet" },
        "Fetch and accept it on the page Images. Then describe the Cube yourself, or read its " +
          "settings from a manifest file.",
      ),
      element(
        "div",
        { class: "buttons left" },
        element("a", { href: "#create/own", class: "button" }, "Describe it yourself"),
        element("a", { href: "#images", class: "button plain" }, "Fetch an image"),
      ),
    ),
  ];
}
