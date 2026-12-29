// A form that writes the manifest of a new Cube.

import { short } from "./format.js";
import { give } from "./orders.js";
import { button, element, facts, field, notice, section } from "./page.js";
import { data } from "./server.js";

/** What an image folder contains. */
interface Image {
  image: string;
  signer: string;
  about: string;
  command: string[];
  user: string;
}

type Row = { whole: HTMLElement; values: () => Record<string, string | number> };

/** A list of entries that can be extended. */
function rows(label: string, one: () => Row): { whole: HTMLElement; all: () => Row[] } {
  let all: Row[] = [];
  const list = element("div", {});
  const add = () => {
    const row = one();
    const remove = button("Remove", () => {
      all = all.filter((other) => other !== row);
      whole.remove();
    }, "plain");
    const whole = element("div", { class: "row" }, row.whole, remove);
    all.push(row);
    list.append(whole);
  };
  return { whole: element("div", {}, list, button(label, add, "plain")), all: () => all };
}

function folder(named: boolean): Row {
  const name = field("Name", { value: "data", required: true });
  const path = field("Folder in the Cube", { placeholder: "/tmp", required: true });
  const room = field("MiB", { type: "number", min: 1, value: named ? 1024 : 16, required: true });
  const inputs = [named ? name.whole : null, path.whole, room.whole];
  return {
    whole: element("div", { class: "fields" }, ...inputs),
    values: () => ({
      ...(named ? { name: name.input.value.trim() } : {}),
      path: path.input.value.trim(),
      sizeMib: room.input.valueAsNumber,
    }),
  };
}

/** The page. */
export function createPage(preset: string, started: (cube: string) => void): Node[] {
  const name = field("Name", { value: preset, required: true }, "Lowercase letters, digits and -");
  const images = field(
    "Image folder on the server",
    { placeholder: "/srv/images/web", required: true },
    "It must be signed with a trusted key",
  );
  const number = (label: string, value: number, min: number, hint = "") =>
    field(label, { type: "number", value, min, required: true }, hint);
  const memory = number("Memory in MiB", 256, 16);
  const processor = number("Processor in percent", 100, 1, "100 is one complete core");
  const processes = number("Processes", 100, 1);
  const patience = number("Seconds for an orderly stop", 30, 1);
  const command = field("Command", {}, 'As JSON, for example ["/bin/app", "--verbose"]');
  const user = field("User", {}, "Name or number from the image");
  const again = element("input", { type: "checkbox", checked: true });
  const writable = rows("Add a temporary folder", () => folder(false));
  const volumes = rows("Add a volume", () => folder(true));
  const about = element("div", {});

  const inspect = async () => {
    const image = await data<Image>({ ask: "image", folder: images.input.value.trim() });
    about.replaceChildren(
      facts([
        ["Image", element("code", { title: image.image }, short(image.image))],
        ["Signed by", element("code", { title: image.signer }, short(image.signer))],
        ["About", element("pre", {}, image.about)],
        ["Program", element("code", {}, JSON.stringify(image.command))],
        ["User", image.user || "none named, please choose one below"],
      ]),
    );
    return image;
  };
  const manifest = (image: Image) => ({
    version: 1,
    image: image.image,
    label: "L1",
    ...(command.input.value.trim() ? { command: JSON.parse(command.input.value) } : {}),
    ...(user.input.value.trim() ? { user: user.input.value.trim() } : {}),
    memoryMib: memory.input.valueAsNumber,
    cpuPercent: processor.input.valueAsNumber,
    processes: processes.input.valueAsNumber,
    writable: writable.all().map((row) => row.values()),
    volumes: volumes.all().map((row) => row.values()),
    stopTimeoutSeconds: patience.input.valueAsNumber,
    restart: again.checked,
  });
  const form = element("form", {});
  const start = async () => {
    if (!form.reportValidity()) return;
    const cube = name.input.value.trim();
    const text = JSON.stringify(manifest(await inspect()), null, 2);
    const folder = images.input.value.trim();
    const order = { order: "startCube", cube, manifest: text, images: folder };
    if (await give(order, `Start ${cube}`)) started(cube);
  };
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    section(
      "Image",
      element("div", { class: "fields" }, name.whole, images.whole),
      button("Look at the image", inspect, "plain"),
      about,
    ),
    section(
      "Limits",
      element("div", { class: "fields" }, memory.whole, processor.whole, processes.whole),
    ),
    section(
      "Data",
      element("p", { class: "quiet" }, "Volumes are encrypted and kept. They need a KMS."),
      volumes.whole,
      element("p", { class: "quiet" }, "Temporary folders are empty after every start."),
      writable.whole,
    ),
    section(
      "Program",
      element("div", { class: "fields" }, command.whole, user.whole, patience.whole),
      element("label", { class: "check" }, again, "Start it again after its end and after a restart"),
    ),
    notice("", "Connections to other Cubes are allowed separately, after the start or before."),
    element("div", { class: "buttons" }, button("Look at what will happen", start, "large")),
  );
  return [element("h1", {}, "New Cube"), form];
}
