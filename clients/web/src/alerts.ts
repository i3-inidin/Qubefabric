// Who is told outside of this server when something is wrong.

import { form } from "./choice.js";
import { moment } from "./format.js";
import { give } from "./orders.js";
import { explanation, hasIssue, state } from "./overview.js";
import { area, button, element, extra, facts, field, notice, section, table } from "./page.js";
import type { Alerts, Overview } from "./server.js";

type Receiver = Alerts["receivers"][number];

const TOPICS: [string, string][] = [
  ["cubes", "Cubes that do not run or do not work"],
  ["care", "Weaknesses, newer versions and strange behavior"],
  ["backup", "Backups"],
  ["internet", "Websites, certificates and the gateway"],
  ["server", "The server itself: disks, memory, logs, software, restarts"],
];

/** Boxes for what somebody wants to know. All of them is the same as none. */
function interests(present: string[]): { whole: HTMLElement; chosen: () => string } {
  const boxes = TOPICS.map(([name, text]) => {
    const checked = !present.length || present.includes(name);
    const input = element("input", { type: "checkbox", checked });
    return { name, input, whole: element("label", { class: "check all" }, input, text) };
  });
  const chosen = () => {
    const names = boxes.filter(({ input }) => input.checked).map(({ name }) => name);
    return names.length === boxes.length ? "" : names.join(",");
  };
  return { whole: element("div", { class: "all" }, ...boxes.map(({ whole }) => whole)), chosen };
}

/** Either a web address or a mail server. */
function receiver(first: boolean, refresh: () => void): HTMLElement {
  const name = field(
    "Name",
    { value: first ? "main" : "", required: true, pattern: "[a-z0-9]([a-z0-9\\-]*[a-z0-9])?" },
    "Small letters, numbers and hyphens. A name that is there already is replaced",
  );
  const { whole: topics, chosen } = interests([]);
  const kind = element(
    "select",
    {},
    element("option", { value: "mail" }, "Mail"),
    element("option", { value: "web" }, "Web address, for example of Slack or Mattermost"),
  );
  const hook = field(
    "Address",
    { type: "url", required: true, placeholder: "https://hooks.example.org/..." },
    "It gets JSON with the field text",
  );
  const server = field(
    "Mail server",
    { required: true, placeholder: "smtps://mail.example.org" },
    "Or smtp://mail.example.org:587. Always encrypted",
  );
  const from = field("Sender", { type: "email", required: true, placeholder: "server@example.org" });
  const to = field(
    "Receivers",
    { type: "email", multiple: true, required: true, placeholder: "kim@example.org" },
    "Several with commas between them",
  );
  const account = field("Account at the mail server", {}, "Empty if it does not ask for one");
  const password = field("Its password", { type: "password", autocomplete: "new-password" });
  const certificate = area(
    "Certificate of the other side",
    4,
    "-----BEGIN …",
    "Only if this server does not know who issued it",
  );
  certificate.input.required = false;
  const mail = [server, from, to, account, password];
  const adapt = () => {
    const isMail = kind.value === "mail";
    hook.whole.hidden = isMail;
    hook.input.disabled = isMail;
    for (const { whole, input } of mail) {
      whole.hidden = !isMail;
      input.disabled = !isMail;
    }
  };
  kind.addEventListener("change", adapt);
  adapt();
  const send = () => {
    const isMail = kind.value === "mail";
    const value = (input: HTMLInputElement) => (isMail ? input.value.trim() : "");
    const order = {
      order: "setAlerts",
      name: name.input.value.trim(),
      address: (isMail ? server : hook).input.value.trim(),
      from: value(from.input),
      to: value(to.input),
      account: value(account.input),
      password: isMail ? password.input.value : "",
      certificate: certificate.input.value,
      topics: chosen(),
    };
    return give(order, "Tell somebody when something is wrong").then(refresh);
  };
  return form(
    "Look at what will happen",
    send,
    name.whole,
    element("label", {}, element("span", {}, "How"), kind),
    hook.whole,
    ...mail.map(({ whole }) => whole),
    certificate.whole,
    topics,
  );
}

/** What is wrong from when on. */
function rules({ rules }: Alerts, refresh: () => void): HTMLElement {
  const percent = (label: string, value: number) =>
    field(label, { type: "number", min: 1, max: 99, value: value || "" }, "Empty: nobody looks");
  const disk = percent("Disk of the server in percent", rules.disk);
  const memory = percent("Memory of the server in percent", rules.memory);
  const processor = percent("Processors of the server in percent", rules.processor);
  const cube = percent("Memory of a Cube in percent", rules.cubeMemory);
  const after = field(
    "Told after minutes",
    { type: "number", min: 1, max: 1440, value: rules.after, required: true },
    "What is over sooner is no message",
  );
  const again = field(
    "Told again after hours",
    { type: "number", min: 1, max: 720, value: rules.again || "" },
    "Empty: once only",
  );
  const all = [disk, memory, processor, cube, after, again];
  const set = () => {
    const [disk, memory, processor, cubeMemory, after, again] = all.map(
      ({ input }) => input.value || "off",
    );
    const order = { order: "setAlertRules", disk, memory, processor, cubeMemory, after, again };
    return give(order, "Limits").then(refresh);
  };
  const limit = (value: number) => (value ? `from ${value} %` : "nobody looks");
  return section(
    "When something is a problem",
    facts([
      ["Disk", limit(rules.disk)],
      ["Memory", limit(rules.memory)],
      ["Processors", limit(rules.processor)],
      ["Memory of a Cube", limit(rules.cubeMemory)],
      [
        "Told",
        `after ${rules.after} min, ${rules.again ? `again every ${rules.again} h` : "once only"}`,
      ],
    ]),
    extra("Choose the limits", "Look at the limits", all.map(({ whole }) => whole), set),
  );
}

/** One receiver, and what can be done with it. */
function present(one: Receiver, refresh: () => void): HTMLElement {
  const { name } = one;
  const test = () => give({ order: "testAlerts", name }, "Send a test").then(refresh);
  const off = () => give({ order: "clearAlerts", name }, "End the alerts").then(refresh);
  const { whole, chosen } = interests(one.topics);
  const choose = () =>
    give(
      {
        order: "setAlerts",
        name,
        address: "",
        from: "",
        to: "",
        account: "",
        password: "",
        certificate: "",
        topics: chosen(),
      },
      "Topics",
    ).then(refresh);
  return section(
    name,
    one.failure ? notice("warn", `The latest message could not be sent: ${one.failure}.`) : null,
    facts([
      [one.mail ? "By mail" : "Web address", one.about],
      ["About", one.topics.join(", ") || "everything"],
      ["Latest message", one.sent ? moment(one.sent) : "none was needed yet"],
    ]),
    element(
      "div",
      { class: "buttons left" },
      button("Send a test", test),
      button(`Do not tell ${name} any more`, off, "danger"),
    ),
    extra("Choose what it is told", "Look at the topics", [whole], choose),
  );
}

/** Who is told, and how somebody else is added. */
function told({ receivers }: Alerts, refresh: () => void): HTMLElement[] {
  const empty = section(
    "Who is told",
    element("p", { class: "quiet" }, "Nobody yet. Problems only show here."),
    receiver(true, refresh),
  );
  if (!receivers.length) return [empty];
  return [
    ...receivers.map((one) => present(one, refresh)),
    element(
      "details",
      {},
      element("summary", {}, "Tell somebody else as well, or change one of them"),
      receiver(false, refresh),
    ),
    element(
      "p",
      { class: "quiet" },
      "A server that is off tells nobody. Let something outside of it notice that.",
    ),
  ];
}

/** One of its pages. */
export function alertsPage(sub: string, { server }: Overview, refresh: () => void): Node[] {
  const title = element("h1", {}, "Alerts");
  if (sub === "receivers") return [title, ...told(server.alerts, refresh)];
  if (sub === "limits") return [title, rules(server.alerts, refresh)];
  const affected = server.cubes.filter(hasIssue).map((cube) => {
    const [title, reason] = explanation(cube);
    const href = cube.name === "ingress" ? "#ingress" : `#cube/${cube.name}`;
    return [element("a", { href, class: "name" }, cube.name), state(cube), reason || title];
  });
  return [
    title,
    element(
      "p",
      { class: "quiet" },
      "Tells somebody when a Cube does not run although it is supposed to, a disk fills up, or a " +
        "backup or certificate is missing. And when that is over.",
    ),
    section("Current issues", table(["Name", "State", "Details"], affected, "No Cube has a problem.")),
  ];
}
