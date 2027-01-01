// How a website treats its visitors: paths, who gets in, sizes and times.

import { chooser, form, number } from "./choice.js";
import type { Order } from "./orders.js";
import { area, badge, button, element, field, notice } from "./page.js";
import type { Overview } from "./server.js";

type Site = Overview["server"]["sites"][number];
type Change = (order: Order, title: string) => Promise<void>;

/** What differs from a website that nobody has changed, in short. */
export function summary({ manner }: Site): HTMLElement | null {
  const words = [
    manner.paths.length > 0 && `${manner.paths.length} paths`,
    manner.from.length > 0 && "some networks only",
    manner.login && "with a password",
    manner.upload && `up to ${manner.upload} MiB`,
    manner.onward && `sends on to ${manner.onward}`,
  ].filter((word): word is string => Boolean(word));
  return words.length > 0
    ? element("div", {}, ...words.map((word) => badge(word, "")))
    : null;
}

function check(text: string, hint: string, checked: boolean) {
  const input = element("input", { type: "checkbox", checked });
  const label = element("span", {}, text, element("span", { class: "hint" }, hint));
  return { input, whole: element("label", { class: "check" }, input, label) };
}

function visitors(site: Site, change: Change): HTMLElement {
  const { name, manner } = site;
  const remove = (account: string) => () =>
    change({ order: "removeVisitor", name, account }, `Remove ${account}`);
  const account = field("Name", { required: true, autocomplete: "off" });
  const password = field(
    "Password",
    { type: "password", required: true, minlength: 10, autocomplete: "new-password" },
    "At least 10 characters",
  );
  const send = () =>
    change(
      {
        order: "setVisitor",
        name,
        account: account.input.value.trim(),
        password: password.input.value,
      },
      `Let somebody into ${name}`,
    );
  return element(
    "details",
    {},
    element("summary", {}, `Visitors with a password (${manner.visitors.length})`),
    manner.login
      ? null
      : notice("", "This website does not ask for passwords. Choose that under Settings."),
    ...manner.visitors.map((visitor) =>
      element(
        "div",
        { class: "buttons left" },
        element("span", {}, visitor),
        button("Remove", remove(visitor), "danger"),
      ),
    ),
    form("Let in", send, account.whole, password.whole),
  );
}

/** Everything about one website that can be changed while it is published. */
export function settings(site: Site, names: string[], change: Change): HTMLElement {
  const { manner } = site;
  const cube = chooser("Cube with the pages", names);
  cube.input.value = site.cube;
  const port = number("Its port");
  port.input.value = String(site.port);
  const paths = area(
    "Paths with pages from other Cubes",
    3,
    "/api=api:8080",
    "One in each line. With a slash at the end, /api=api:8080/, the Cube does not get to see /api",
  );
  paths.input.required = false;
  paths.input.value = manner.paths.join("\n");
  const from = field(
    "Only visitors from these networks",
    { value: manner.from.join(", "), placeholder: "203.0.113.0/24" },
    "With commas between them. Empty: everybody",
  );
  const login = check("Ask for a name and a password", "Each visitor needs one of their own", manner.login);
  const size = (label: string, value: number | null, hint: string) =>
    field(label, { type: "number", min: 1, value: value ?? "" }, hint);
  const upload = size("Largest upload in MiB", manner.upload, "Empty: any size");
  const answer = size("Longest answer in seconds", manner.answer, "Empty: as long as the pages need");
  const silence = size("Longest silence in seconds", manner.silence, "Empty: 300");
  const onward = field(
    "Send all visitors on to",
    { value: manner.onward ?? "", placeholder: "www.example.org" },
    "Another website. Empty: show the pages",
  );
  const strict = check(
    "Browsers only use encrypted connections",
    "They remember that for a year (HSTS)",
    manner.strict,
  );
  const send = () =>
    change(
      {
        order: "shapeSite",
        name: site.name,
        to: `${cube.input.value}:${port.input.value}`,
        paths: paths.input.value.trim(),
        from: from.input.value.trim(),
        login: login.input.checked ? "on" : "off",
        upload: upload.input.value || "any",
        answer: answer.input.value || "any",
        silence: silence.input.value || "any",
        onward: onward.input.value.trim() || "none",
        strict: strict.input.checked ? "on" : "off",
      },
      `Settings of ${site.name}`,
    );
  return element(
    "div",
    {},
    summary(site),
    element(
      "details",
      {},
      element("summary", {}, "Settings"),
      form(
        "Look at the change",
        send,
        cube.whole,
        port.whole,
        paths.whole,
        from.whole,
        login.whole,
        upload.whole,
        answer.whole,
        silence.whole,
        onward.whole,
        strict.whole,
      ),
    ),
    visitors(site, change),
  );
}
