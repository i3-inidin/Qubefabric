// The page on which a new Cube is described, and on which an existing one gets
// other settings or a new version.

import { chooser } from "./choice.js";
import { short } from "./format.js";
import { closed } from "./machine.js";
import { type Manifest, settings } from "./manifest.js";
import { give } from "./orders.js";
import { button, element, facts, field, notice, section, tell } from "./page.js";
import { data, type Overview, text } from "./server.js";
import { sheets } from "./sheets.js";
import { matching, steps, type Template } from "./templates.js";

/** What an image folder contains. */
interface Image {
  image: string;
  signer: string;
  about: string;
  command: string[];
  user: string;
  folders: string[];
  ports: string[];
}

const PRESENT = "the image it has now";
const ELSEWHERE = "another folder on the server";

/** Chooses the image: the present one, one that was fetched, or a folder. */
function source(present: string | undefined, { server }: Overview, preset: string | undefined) {
  const accepted = server.images.filter((image) => image.accepted);
  const names = accepted.map(({ image, name }) => `${name}, ${short(image)}`);
  const choice = chooser("Image", [...(present ? [PRESENT] : []), ...names, ELSEWHERE]);
  const wanted = accepted.findIndex(({ image }) => image === preset);
  if (names[wanted]) choice.input.value = names[wanted];
  const folder = field(
    "Image folder on the server",
    { placeholder: "/srv/images/web" },
    "It must be signed with a trusted key",
  );
  const about = element("div", {});
  const chosen = (): string => {
    if (choice.input.value === PRESENT) return "";
    const place = names.indexOf(choice.input.value);
    return accepted[place]?.folder ?? folder.input.value.trim();
  };
  const look = async (): Promise<{ image: string; images: string }> => {
    const images = chosen();
    if (!images && present) return { image: present, images: server.stock };
    const image = await data<Image>({ ask: "image", folder: images });
    about.replaceChildren(
      facts([
        ["Image", element("code", { title: image.image }, short(image.image))],
        ["Signed by", element("code", { title: image.signer }, short(image.signer))],
        ["About", element("pre", {}, image.about)],
        ["Program", element("code", {}, JSON.stringify(image.command))],
        ["User", image.user || "none named, please choose one below"],
        ["Listens on", image.ports.join(", ")],
        ["Keeps data in", image.folders.join(", ")],
      ]),
    );
    return { image: image.image, images };
  };
  const changed = () => {
    const other = choice.input.value === ELSEWHERE;
    folder.whole.hidden = !other;
    folder.input.required = other;
    about.replaceChildren();
    if (chosen() && !other) look().catch(tell);
  };
  choice.input.addEventListener("change", changed);
  changed();
  return { choice, folder, about, look };
}

/** Fills the form in from a file, or shows what it says as one. */
function asFile(read: (manifest: Manifest) => void, now: () => object): HTMLElement {
  const file = field(
    "Manifest file",
    { type: "file", required: true, accept: ".json", form: "none" },
    "Its settings replace those on the other sheets. Name and image stay",
  );
  const words = element("pre", { class: "output", tabindex: 0, hidden: true });
  const show = () => {
    words.textContent = JSON.stringify(now(), null, 2);
    words.hidden = false;
  };
  const fill = async () => {
    if (!file.input.reportValidity()) return;
    read(JSON.parse((await file.input.files?.[0]?.text()) ?? ""));
  };
  return section(
    "Manifest file",
    element("div", { class: "fields" }, file.whole),
    element(
      "div",
      { class: "buttons left" },
      button("Fill in from this file", fill),
      button("Show these settings as a manifest", show, "plain"),
    ),
    words,
  );
}

/** What a page is about: nothing yet, an image, a template or an existing Cube. */
interface Preset {
  cube?: string;
  image?: string;
  template?: Template;
}

/** The page for a new Cube, or for other settings of an existing one. */
export async function formPage(
  { cube: preset = "", image, template }: Preset,
  overview: Overview,
  done: (cube: string) => void,
  refresh: () => void,
): Promise<Node[]> {
  const ready = template && matching(template, overview);
  if (template && !ready?.accepted) {
    const last = { title: "Describe the Cube", content: () => element("span", {}) };
    return [
      element("h1", {}, `New Cube: ${template.title}`),
      section("On the way to it", steps(template, overview, refresh, last)),
    ];
  }
  const wanted = ready?.image ?? image;
  const { cubes } = overview.server;
  const cube = cubes.find((one) => one.name === preset);
  if (preset && !cube) return [notice("warn", `There is no Cube ${preset}.`)];
  const before: Manifest | undefined =
    cube && cube.state !== "new"
      ? JSON.parse(await text({ ask: "manifest", cube: preset }))
      : undefined;
  const over = !cube || ((cube.state === "ended" || cube.state === "new") && !cube.wanted);
  const name = field(
    "Name",
    { value: preset || (template?.name ?? ""), required: true, ...(cube ? { readonly: true } : {}) },
    cube ? "" : "Lowercase letters, digits and -",
  );
  const origin = source(before?.image, overview, wanted);
  let current = settings(preset, before ?? template?.manifest(overview), overview);
  const basis = section(
    "Image",
    element("div", { class: "fields" }, name.whole, origin.choice.whole, origin.folder.whole),
    element(
      "div",
      { class: "buttons left" },
      button("Look at the image", origin.look, "plain"),
      element("a", { href: "#images/fetch", class: "button plain" }, "Fetch another image"),
    ),
    origin.about,
  );
  const all = sheets("Settings of the Cube");
  const fill = (manifest: Manifest) => {
    current = settings(preset, manifest, overview);
    lay();
  };
  const file = asFile(fill, () => current.values());
  const lay = () => all.set([["Name and image", [basis]], ...current.sheets, ["Manifest", [file]]]);
  lay();

  // While somebody describes a Cube, the page does not renew itself.
  const form = element("form", { class: "calm" });
  const send = async () => {
    if (!all.check(form)) return;
    const target = name.input.value.trim();
    const { image: digest, images } = await origin.look();
    const values = current.values();
    // Without this, a machine would look for its disk in vain.
    for (const to of await closed(target, !cube, values)) {
      const order = { order: "allowInternet", cube: target, to };
      if (!(await give(order, `Allow ${target} to reach ${to}`))) return;
    }
    const { version, ...rest } = values;
    const manifest = JSON.stringify({ version, image: digest, ...rest }, null, 2);
    const order = { order: over ? "startCube" : "updateCube", cube: target, manifest, images };
    if (await give(order, `${over ? "Start" : "Change"} ${target}`)) done(target);
  };
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    all.names,
    all.panels,
    over
      ? notice("", "Connections to other Cubes are allowed separately, after the start or before.")
      : notice("", "It restarts with the new settings once nobody is connected to it any more."),
    element("div", { class: "buttons" }, button("Look at what will happen", send, "large")),
  );
  return [
    element("h1", {}, cube ? `Change ${preset}` : template ? `New Cube: ${template.title}` : "New Cube"),
    ...(template?.notes(overview) ?? []).map((words) => notice("", words)),
    form,
  ];
}
