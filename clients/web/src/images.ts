// Images: fetching them, looking at what is in them, and accepting them.

import { checks } from "./care.js";
import { moment, short, size } from "./format.js";
import { give } from "./orders.js";
import { area, badge, button, element, extra, field, notice, section, table } from "./page.js";
import type { FetchedImage, Overview } from "./server.js";

/** What is under way, or why the latest fetch failed. */
export function latest({ server }: Overview, refresh: () => void): HTMLElement | null {
  const { fetch } = server;
  if (!fetch) return null;
  if (!fetch.running) {
    return notice("bad", element("strong", {}, `${fetch.name} was not fetched`), element("pre", {}, fetch.detail));
  }
  const cancel = () => give({ order: "cancelFetch" }, `End the fetch of ${fetch.name}`).then(refresh);
  return notice(
    "",
    element("strong", {}, `Fetching ${fetch.name}`),
    element("pre", {}, fetch.detail || "beginning"),
    button("End it", cancel, "plain"),
  );
}

function fetching(overview: Overview): HTMLElement {
  const name = field(
    "Name of the image",
    { placeholder: "docker.io/library/nginx:1.29", required: true },
    "With its version. Without a registry, docker.io is meant",
  );
  const account = field("Account at the registry", {}, "Only for images that are not public");
  const secret = element(
    "select",
    {},
    ...overview.server.secrets.map((one) => element("option", {}, one.name)),
  );
  const password = element(
    "label",
    {},
    element("span", {}, "Secret with its password"),
    secret,
    element("span", { class: "hint" }, "Store it under Storage, Secrets first"),
  );
  const ask = element("input", { type: "checkbox", checked: true });
  const send = async () => {
    if (!name.input.reportValidity()) return;
    const who = account.input.value.trim();
    const order = {
      order: "fetchImage",
      name: name.input.value.trim(),
      account: who,
      secret: who ? secret.value : "",
      offline: !ask.checked,
    };
    if (await give(order, "Fetch an image")) {
      name.input.value = "";
      // There it is as soon as it has arrived.
      location.hash = "images";
    }
  };
  return section(
    "Fetch an image",
    element(
      "p",
      { class: "quiet" },
      "To run something from Docker Hub, begin with ",
      element("a", { href: "#create" }, "New Cube"),
      ": it fetches the image and finds the right settings. Helm charts are packages for Kubernetes and do not run here.",
    ),
    element("div", { class: "fields" }, name.whole),
    element(
      "details",
      {},
      element("summary", {}, "More"),
      element("div", { class: "fields" }, account.whole, password),
      element(
        "label",
        { class: "check" },
        ask,
        "Ask osv.dev for known weaknesses. It gets names and versions of packages",
      ),
    ),
    element("div", { class: "buttons left" }, button("Fetch", send)),
  );
}

function known(image: FetchedImage): string {
  if (image.packages === 0) return "no package list";
  const found = image.weaknesses === null ? "not checked" : String(image.weaknesses);
  return `${image.packages} packages, known weaknesses: ${found}`;
}

function all(overview: Overview, refresh: () => void): HTMLElement {
  const change = (order: string, image: FetchedImage, title: string) => () =>
    give({ order, image: image.image }, title).then(refresh);
  const rows = overview.server.images.map((image) => [
    element("span", { title: image.image }, image.name),
    element("span", {}, moment(image.fetched), element("br"), `${size(Math.ceil(image.size / 2 ** 20))}, ${short(image.image)}`),
    known(image),
    image.accepted ? badge("accepted", "good") : badge("not accepted", "warn"),
    element(
      "div",
      { class: "buttons left" },
      image.accepted
        ? element("a", { href: `#adapt/${image.image}`, class: "button" }, "Use it")
        : button("Look and accept", change("acceptImage", image, "Accept an image")),
      button("Remove", change("removeImage", image, "Remove an image"), "danger"),
    ),
  ]);
  return section(
    "Images on this server",
    element(
      "p",
      { class: "quiet" },
      "Nothing runs before somebody has looked at it and accepted it.",
    ),
    table(["Name", "Fetched", "Content", "", ""], rows, "No image has been fetched yet."),
    element("div", { class: "buttons left" }, element("a", { href: "#images/fetch", class: "button plain" }, "Fetch another image")),
  );
}

function trusted(overview: Overview, refresh: () => void): HTMLElement {
  const { keys, ownKey } = overview.server;
  const rows = keys.map((key) => [
    element("code", { title: key }, short(key)),
    key === ownKey ? "this server, for images that are accepted here" : "somebody who signs elsewhere",
    button(
      "Distrust",
      () => give({ order: "distrustKey", key }, "Distrust a key").then(refresh),
      "danger",
    ),
  ]);
  const key = area("Public key", 5, "-----BEGIN …");
  return section(
    "Trusted image keys",
    table(["Key", "Belongs to", ""], rows, "No key is trusted yet. The one of this server follows with the first image."),
    extra("Trust another key", "Look at what will happen", [key.whole], () =>
      give({ order: "trustKey", key: key.input.value }, "Trust a key").then(refresh),
    ),
  );
}

/** One of its pages. */
export function imagesPage(sub: string, overview: Overview, refresh: () => void): Node[] {
  const parts: Record<string, () => HTMLElement> = {
    fetch: () => fetching(overview),
    checks: () => checks(overview, refresh),
    keys: () => trusted(overview, refresh),
  };
  const part = parts[sub];
  const now = sub === "" || sub === "fetch" ? latest(overview, refresh) : null;
  return [
    element("h1", {}, "Images"),
    ...(now ? [now] : []),
    part ? part() : all(overview, refresh),
  ];
}
