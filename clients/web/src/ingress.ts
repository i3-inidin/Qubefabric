// The Cube that receives the visitors of websites, and everything that leads into
// this server.

import { addressSection } from "./address.js";
import { chooser, form, number, portField } from "./choice.js";
import { actions, condition, output, usage } from "./cube.js";
import { give, type Order } from "./orders.js";
import { state } from "./overview.js";
import { button, element, notice, section, table } from "./page.js";
import type { Cube, FetchedImage, Overview } from "./server.js";
import { websites } from "./sites.js";
import { INGRESS, steps } from "./templates.js";

type Change = (order: Order, title: string) => Promise<void>;

function ports({ server }: Overview, names: string[], change: Change): HTMLElement {
  const close = (port: string) => () =>
    change({ order: "closePort", port }, `Close port ${port}`);
  const rows = server.ports.map(({ port, cube, at, proxyProtocol }) => [
    port,
    `→ ${cube}:${at}`,
    proxyProtocol ? "learns the address of visitors" : "",
    button("Close", close(port), "danger"),
  ]);
  const port = portField("Port of this server");
  const cube = chooser("Leads to the Cube", names);
  const at = number("Port of the Cube");
  const introduce = element("input", { type: "checkbox" });
  const open = () => {
    const order = {
      order: "openPort",
      port: port.value(),
      cube: cube.input.value,
      at: at.input.value,
      proxyProtocol: introduce.checked,
    };
    return change(order, "Open a port");
  };
  return section(
    "Open ports",
    element(
      "p",
      { class: "quiet" },
      "For everything that is no website. Whoever connects talks to the program itself.",
    ),
    table(["Port", "Leads to", "", ""], rows, "None."),
    form(
      "Open",
      open,
      port.port,
      port.kind,
      cube.whole,
      at.whole,
      element(
        "label",
        { class: "check" },
        introduce,
        " The program expects the PROXY protocol with the address of each visitor (only TCP)",
      ),
    ),
  );
}

/** Three steps to a running Cube, with settings that fit. */
function setUp(overview: Overview, refresh: () => void): HTMLElement {
  const start = (image: FetchedImage) => () => {
    const { version, ...rest } = INGRESS.manifest(overview);
    const manifest = JSON.stringify({ version, image: image.image, ...rest }, null, 2);
    const order = { order: "startCube", cube: INGRESS.name, manifest, images: image.folder };
    return give(order, "Start ingress").then(refresh);
  };
  const last = {
    title: "Start it",
    content: (image: FetchedImage) =>
      element(
        "div",
        { class: "buttons left" },
        button("Start ingress", start(image)),
        element("a", { href: "#template/ingress", class: "button plain" }, "Change its settings first"),
      ),
  };
  return section(
    "Set up ingress",
    element(
      "p",
      { class: "quiet" },
      "Websites need one Cube that receives their visitors. Its program is Envoy. Names, " +
        "certificates and the way to the pages are set by Qubefabric.",
    ),
    steps(INGRESS, overview, refresh, last),
  );
}

/** One of its pages. */
export function ingressPage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const { cubes, egress } = overview.server;
  const names = cubes.map((cube) => cube.name).sort();
  const change: Change = (order, title) => give(order, title).then(refresh);
  const cube = cubes.find(({ name }) => name === INGRESS.name);
  const there = cube && cube.state !== "new" ? cube : undefined;
  const parts: Record<string, () => HTMLElement> = {
    websites: () => websites(overview, names, change),
    ports: () => ports(overview, names, change),
    address: () => addressSection(overview, change),
  };
  const own: Record<string, (cube: Cube) => HTMLElement> = {
    usage,
    visits: (cube) => output(cube, "Visits and messages"),
  };
  const first = there
    ? [actions(there, overview.server.stock, refresh), condition(there)]
    : [setUp(overview, refresh)];
  const part = parts[sub]?.() ?? (there && own[sub]?.(there));
  return [
    element(
      "div",
      { class: "title" },
      element("h1", {}, "Ingress"),
      there ? state(there) : null,
    ),
    sub ? "" : element(
      "p",
      { class: "quiet" },
      "The way in. Nobody on the internet reaches a Cube unless it is listed here.",
    ),
    egress.running
      ? ""
      : notice("bad", "The gateway is not running. Nobody gets in at the moment.", " ", element("a", { href: "#egress/gateway" }, "Look at it")),
    there?.waiting ? notice("warn", element("pre", {}, there.waiting)) : "",
    ...(part ? [part] : first),
  ].filter((part): part is HTMLElement => part !== "");
}
