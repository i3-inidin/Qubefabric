// Who is told outside of this server when something is wrong.

import { form } from "./choice.js";
import { moment } from "./format.js";
import { give } from "./orders.js";
import { area, button, element, facts, field, notice, section } from "./page.js";
import type { Overview } from "./server.js";

/** Either a web address or a mail server. */
function receiver(refresh: () => void): HTMLElement {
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
      address: (isMail ? server : hook).input.value.trim(),
      from: value(from.input),
      to: value(to.input),
      account: value(account.input),
      password: isMail ? password.input.value : "",
      certificate: certificate.input.value,
    };
    return give(order, "Tell somebody when something is wrong").then(refresh);
  };
  return form(
    "Look at what will happen",
    send,
    element("label", {}, element("span", {}, "How"), kind),
    hook.whole,
    ...mail.map(({ whole }) => whole),
    certificate.whole,
  );
}

/** The page. */
export function alertsPage({ server }: Overview, refresh: () => void): Node[] {
  const { target, sent, failure } = server.alerts;
  const test = () => give({ order: "testAlerts" }, "Send a test").then(refresh);
  const off = () => give({ order: "clearAlerts" }, "End the alerts").then(refresh);
  return [
    element("h1", {}, "Alerts"),
    element(
      "p",
      { class: "quiet" },
      "Tells somebody when a Cube does not run although it is supposed to, a disk fills up, or a " +
        "backup or certificate is missing. And when that is over.",
    ),
    failure ? notice("warn", `The latest message could not be sent: ${failure}.`) : "",
    target
      ? section(
          "Who is told",
          facts([
            [target.mail ? "By mail" : "Web address", target.about],
            ["Latest message", sent ? moment(sent) : "none was needed yet"],
          ]),
          element(
            "div",
            { class: "buttons left" },
            button("Send a test", test),
            button("No more alerts", off, "danger"),
          ),
          element(
            "details",
            {},
            element("summary", {}, "Tell somebody else instead"),
            receiver(refresh),
          ),
        )
      : section(
          "Who is told",
          element("p", { class: "quiet" }, "Nobody yet. Problems only show here."),
          receiver(refresh),
        ),
    element(
      "p",
      { class: "quiet" },
      "A server that is off tells nobody. Let something outside of it notice that.",
    ),
  ].filter((part): part is HTMLElement => part !== "");
}
