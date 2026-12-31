// The page on which a new Cube is described, and on which an existing one gets
// other settings or a new version.

import { chooser } from "./choice.js";
import { short } from "./format.js";
import { type Manifest, settings } from "./manifest.js";
import { give } from "./orders.js";
import { button, element, facts, field, notice, section, tell } from "./page.js";
import { data, type Overview, text } from "./server.js";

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

/** The page: for a new Cube, perhaps with a certain image, or for an existing one. */
export async function formPage(
  { cube: preset = "", image: wanted }: { cube?: string; image?: string },
  overview: Overview,
  done: (cube: string) => void,
): Promise<Node[]> {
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
    { value: preset, required: true, ...(cube ? { readonly: true } : {}) },
    cube ? "" : "Lowercase letters, digits and -",
  );
  const image = source(before?.image, overview, wanted);
  const { parts, values } = settings(preset, before, overview);

  const form = element("form", {});
  const send = async () => {
    if (!form.reportValidity()) return;
    const target = name.input.value.trim();
    const { image: digest, images } = await image.look();
    const { version, ...rest } = values();
    const manifest = JSON.stringify({ version, image: digest, ...rest }, null, 2);
    const order = { order: over ? "startCube" : "updateCube", cube: target, manifest, images };
    if (await give(order, `${over ? "Start" : "Change"} ${target}`)) done(target);
  };
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    section(
      "Image",
      element("div", { class: "fields" }, name.whole, image.choice.whole, image.folder.whole),
      element(
        "div",
        { class: "buttons left" },
        button("Look at the image", image.look, "plain"),
        element("a", { href: "#images", class: "button plain" }, "Fetch another image"),
      ),
      image.about,
    ),
    ...parts,
    over
      ? notice("", "Connections to other Cubes are allowed separately, after the start or before.")
      : notice("", "It restarts with the new settings once nobody is connected to it any more."),
    element("div", { class: "buttons" }, button("Look at what will happen", send, "large")),
  );
  return [element("h1", {}, cube ? `Change ${preset}` : "New Cube"), form];
}
