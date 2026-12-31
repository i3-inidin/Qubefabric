// One Cube: what it does, what it says, and what can be done with it.

import { short, size } from "./format.js";
import { give } from "./orders.js";
import { detail, state } from "./overview.js";
import { button, element, facts, notice, section, table, tell } from "./page.js";
import { type Cube, type Overview, text } from "./server.js";

/** Lines of output on the page. */
const LINES = 200;

function digest(name: string | null | undefined): HTMLElement | null {
  return name ? element("code", { title: name }, short(name)) : null;
}

function actions(cube: Cube, stock: string, refresh: () => void): HTMLElement {
  const order = (order: string, title: string) => () =>
    give({ order, cube: cube.name }, title).then(refresh);
  const over = (cube.state === "ended" || cube.state === "new") && !cube.wanted;
  // With the settings and the image of its latest run.
  const again = (order: string, title: string) => async () => {
    const manifest = await text({ ask: "manifest", cube: cube.name });
    await give({ order, cube: cube.name, manifest, images: stock }, title);
    refresh();
  };
  const remove = async () => {
    if (await give({ order: "removeCube", cube: cube.name }, `Delete ${cube.name}`)) {
      location.hash = "";
    } else refresh();
  };
  const change = element("a", { href: `#change/${cube.name}`, class: "button plain" }, "Change");
  if (over) {
    const start = again("startCube", `Start ${cube.name}`);
    return element(
      "div",
      { class: "buttons" },
      cube.state === "new" ? null : button("Start", start),
      change,
      button("Delete", remove, "danger"),
    );
  }
  return element(
    "div",
    { class: "buttons" },
    cube.former
      ? button("Return to the former version", order("revertCube", `Return ${cube.name}`), "plain")
      : null,
    change,
    button("Restart", again("updateCube", `Restart ${cube.name}`), "plain"),
    button("Stop", order("stopCube", `Stop ${cube.name}`)),
    button("End by force", order("forceEnd", `End ${cube.name} by force`), "danger"),
  );
}

function output(cube: Cube): HTMLElement {
  const words = element("pre", { class: "output", tabindex: 0 }, "");
  const load = async () => {
    const said = await text({ ask: "output", cube: cube.name, last: LINES });
    words.textContent = said || "It has not written anything yet.";
    words.scrollTop = words.scrollHeight;
  };
  load().catch(tell);
  return section("Output", button("Read again", load, "plain"), words);
}

/** The page. */
export function cubePage(name: string, overview: Overview, refresh: () => void): Node[] {
  const { cubes, connections, volumes, stock } = overview.server;
  const cube = cubes.find((one) => one.name === name);
  if (!cube) return [notice("warn", `There is no Cube ${name}.`)];
  const links = connections
    .filter((rule) => rule.from === name || rule.to === name)
    .map((rule) =>
      rule.from === name
        ? ["may reach", rule.to, String(rule.port)]
        : ["reachable for", rule.from, String(rule.port)],
    );
  const own = volumes
    .filter((volume) => volume.cube === name)
    .map((volume) => [volume.name, size(volume.sizeMib), volume.inUse ? "in use" : "closed"]);
  return [
    element("div", { class: "title" }, element("h1", {}, name), state(cube)),
    cube.waiting ? notice("warn", element("pre", {}, cube.waiting)) : "",
    cube.supervised === false
      ? notice("warn", "Nobody watches this Cube. Please stop it and start it again.")
      : "",
    actions(cube, stock, refresh),
    section(
      "State",
      facts([
        ["Now", detail(cube) || cube.state],
        ["Run", cube.instance ?? null],
        ["Image", digest(cube.image)],
        ["Signed by", digest(cube.signer)],
        ["Identity", digest(cube.identity)],
        ["Again", cube.wanted ? "starts by itself after its end and after a restart" : "never by itself"],
      ]),
    ),
    output(cube),
    section(
      "Connections",
      table(["", "Cube", "Port"], links, "No connection is allowed."),
      element("a", { href: "#connections" }, "Change connections"),
    ),
    section("Volumes", table(["Name", "Size", ""], own, "It keeps no data.")),
  ].filter((part): part is HTMLElement => part !== "");
}
