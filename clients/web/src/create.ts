// The page on which a new Cube is described, and on which an existing one gets
// other settings or a new version.

import { short } from "./format.js";
import { type Manifest, settings } from "./manifest.js";
import { give } from "./orders.js";
import { button, element, facts, field, notice, section } from "./page.js";
import { data, type Overview, text } from "./server.js";

/** What an image folder contains. */
interface Image {
  image: string;
  signer: string;
  about: string;
  command: string[];
  user: string;
}

/** Chooses the image: the present one, or one from a folder. */
function source(present: string | undefined, stock: string) {
  const folder = field(
    "Image folder on the server",
    { placeholder: "/srv/images/web", ...(present ? {} : { required: true }) },
    present ? "Empty: the image stays as it is" : "It must be signed with a trusted key",
  );
  const about = element("div", {});
  const look = async (): Promise<{ image: string; images: string }> => {
    const images = folder.input.value.trim();
    if (!images && present) return { image: present, images: stock };
    const image = await data<Image>({ ask: "image", folder: images });
    about.replaceChildren(
      facts([
        ["Image", element("code", { title: image.image }, short(image.image))],
        ["Signed by", element("code", { title: image.signer }, short(image.signer))],
        ["About", element("pre", {}, image.about)],
        ["Program", element("code", {}, JSON.stringify(image.command))],
        ["User", image.user || "none named, please choose one below"],
      ]),
    );
    return { image: image.image, images };
  };
  return { folder, about, look };
}

/** The page. Without a name it is about a new Cube. */
export async function formPage(
  preset: string,
  overview: Overview,
  done: (cube: string) => void,
): Promise<Node[]> {
  const { cubes, stock } = overview.server;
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
  const image = source(before?.image, stock);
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
      element("div", { class: "fields" }, name.whole, image.folder.whole),
      button("Look at the image", image.look, "plain"),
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
