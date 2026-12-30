// New versions of Cubes, the restart of the server, and when both may begin.

import { short } from "./format.js";
import { give, type Order } from "./orders.js";
import { area, button, element, facts, field, notice, section } from "./page.js";
import { data, type Overview, type Update, text } from "./server.js";

/** What an image folder contains, as far as it matters here. */
interface Image {
  image: string;
  about: string;
}

function name({ cube }: Update): string {
  return cube ? `Cube ${cube}` : "This server";
}

/** Updates that are under way, for the first page. */
export function hints({ server }: Overview): Node[] {
  return server.updates.map((update) => {
    const words = update.urgent
      ? `${name(update)} has let nobody new in for a long time. `
      : `${name(update)}: ${update.detail}. `;
    const link = element("a", { href: "#updates" }, update.urgent ? "Decide what to do" : "Updates");
    return notice(update.urgent ? "bad" : "", words, link, ".");
  });
}

function one(update: Update, change: (order: Order, title: string) => () => unknown): HTMLElement {
  const { cube } = update;
  const asked = update.detail.includes("Please decide");
  return element(
    "div",
    { class: `notice ${update.urgent ? "bad" : ""}` },
    element("strong", {}, name(update)),
    element("pre", {}, update.detail.split("\nTo continue:")[0]),
    element(
      "div",
      { class: "buttons" },
      asked ? button("Continue", change({ order: "continueUpdate", cube }, "Continue")) : null,
      button("Break off", change({ order: "cancelUpdate", cube }, "Break off"), "plain"),
      button("Do not wait", change({ order: "forceUpdate", cube }, "Do not wait"), "danger"),
    ),
  );
}

function period({ server }: Overview, change: (order: Order, title: string) => () => unknown) {
  const [first = "22:00", last = "04:00"] = server.window?.times.split("-") ?? [];
  const from = field("From", { type: "time", value: first, required: true });
  const to = field("To", { type: "time", value: last, required: true });
  const ask = element("input", { type: "checkbox", checked: server.window?.ask ?? false });
  const form = element(
    "form",
    { class: "fields" },
    from.whole,
    to.whole,
    element("label", { class: "check all" }, ask, "Ask at its end what happens to updates that still wait"),
  );
  form.addEventListener("submit", (event) => event.preventDefault());
  const set = () => {
    if (!form.reportValidity()) return undefined;
    const times = `${from.input.value}-${to.input.value}`;
    return change({ order: "setWindow", times, ask: ask.checked }, "Maintenance window")();
  };
  const clear = change({ order: "clearWindow" }, "Maintenance window");
  return section(
    "Maintenance window",
    element(
      "p",
      { class: "quiet" },
      server.window
        ? `Updates begin between ${server.window.times}, by the clock of the server.`
        : "There is none, updates begin at once.",
      " What has begun is brought to an end.",
    ),
    form,
    element(
      "div",
      { class: "buttons left" },
      button("Set", set),
      server.window ? button("Remove", clear, "plain") : null,
    ),
  );
}

/** The page about everything that is under way. */
export function updatesPage(overview: Overview, refresh: () => void): Node[] {
  const change = (order: Order, title: string) => () => give(order, title).then(refresh);
  const { updates } = overview.server;
  return [
    element("h1", {}, "Updates"),
    section(
      "Under way",
      button("Look again", refresh, "plain"),
      ...(updates.length
        ? updates.map((update) => one(update, change))
        : [element("p", { class: "quiet" }, "No update is under way.")]),
      element("p", { class: "quiet" }, "A new version of a Cube is ordered on its own page."),
    ),
    section(
      "This server",
      element(
        "p",
        { class: "quiet" },
        "Its Cubes stop one after the other, without cutting anybody off. Then it restarts.",
      ),
      button("Restart the server", change({ order: "restartServer" }, "Restart the server"), "danger"),
    ),
    period(overview, change),
  ];
}

/** The page on which a Cube gets a new version. */
export async function updatePage(cube: string, done: () => void): Promise<Node[]> {
  const images = field(
    "Folder with the new image on the server",
    { placeholder: `/srv/images/${cube}`, required: true },
    "It must be signed with a trusted key",
  );
  const manifest = area("Manifest", 18);
  manifest.input.value = await text({ ask: "manifest", cube });
  const about = element("div", {});
  const inspect = async () => {
    const image = await data<Image>({ ask: "image", folder: images.input.value.trim() });
    const fields = JSON.parse(manifest.input.value);
    manifest.input.value = JSON.stringify({ ...fields, image: image.image }, null, 2);
    about.replaceChildren(
      facts([
        ["Image", element("code", { title: image.image }, short(image.image))],
        ["About", element("pre", {}, image.about)],
      ]),
    );
  };
  const form = element("form", {});
  const send = async () => {
    if (!form.reportValidity()) return;
    await inspect();
    const order = {
      order: "updateCube",
      cube,
      manifest: manifest.input.value,
      images: images.input.value.trim(),
    };
    if (await give(order, `Update ${cube}`)) done();
  };
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(
    section(
      "New version",
      element("div", { class: "fields" }, images.whole, manifest.whole),
      button("Look at the image", inspect, "plain"),
      about,
    ),
    element("div", { class: "buttons" }, button("Look at what will happen", send, "large")),
  );
  return [element("h1", {}, `Update ${cube}`), form];
}
