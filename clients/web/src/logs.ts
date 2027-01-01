// How long logs are kept, and which other server gets them.

import { moment } from "./format.js";
import { give } from "./orders.js";
import { area, button, choice, element, extra, facts, field, notice, section } from "./page.js";
import { rootNote } from "./root.js";
import type { Overview } from "./server.js";

/** The part about their folder. */
export function place({ server }: Overview, refresh: () => void): HTMLElement {
  const { folder, detail } = server.logs;
  const name = field(
    "Name of the folder",
    { value: "logs", required: true },
    `It is created in ${server.storage}`,
  );
  const move = () =>
    give({ order: "moveLogs", to: name.input.value.trim() }, "Move the logs").then(refresh);
  return section(
    "Where logs lie",
    facts([["Folder", element("code", {}, folder || "unknown")], ["Room", detail]]),
    rootNote(),
    extra("Move them", "Look at what will happen", [name.whole], move),
  );
}

/** The part about the time. */
export function keeping({ server }: Overview, refresh: () => void): HTMLElement {
  const { days } = server.forwarding;
  const input = field(
    "Days",
    { type: "number", min: 1, max: 36500, value: days ?? "" },
    "Empty: for ever",
  );
  const set = () =>
    give({ order: "keepLogs", days: input.input.value || "forever" }, "Keep the audit").then(refresh);
  return section(
    "How long the audit is kept",
    element(
      "p",
      { class: "quiet" },
      days
        ? `Entries older than ${days} days are removed every day.`
        : "For ever. Nothing of it is removed.",
      " How much of its output a Cube keeps is one of its own settings.",
    ),
    extra("Change the time to keep", "Look at the change", [input.whole], set),
  );
}

/** The part about another server. */
export function forwarding({ server }: Overview, refresh: () => void): HTMLElement {
  const { target, sent, failure } = server.forwarding;
  const address = field(
    "Address of the other server",
    { type: "url", required: true, placeholder: "https://logs.example.org/v1/logs" },
  );
  const shape = choice(
    "Form",
    [
      ["otlp", "OpenTelemetry, for Loki, Elastic, Splunk and others"],
      ["lines", "One JSON object in each line, for Vector, Fluent Bit or Logstash"],
    ],
    target?.form ?? "otlp",
  );
  const account = field("Account there", {}, "Empty for a token, or if it asks for nothing");
  const password = field("Password or token", { type: "password", autocomplete: "new-password" });
  const certificate = area(
    "Certificate of the other server",
    4,
    "-----BEGIN …",
    "Only if this server does not know who issued it",
  );
  certificate.input.required = false;
  const box = (text: string, checked: boolean) => {
    const input = element("input", { type: "checkbox", checked });
    return { input, whole: element("label", { class: "check all" }, input, text) };
  };
  const audit = box("The audit", target?.audit ?? true);
  const output = box("What Cubes write. It can contain personal data and secrets", target?.output ?? false);
  const send = () =>
    give(
      {
        order: "forwardLogs",
        address: address.input.value.trim(),
        form: shape.input.value,
        account: account.input.value.trim(),
        password: password.input.value,
        certificate: certificate.input.value,
        audit: audit.input.checked,
        output: output.input.checked,
      },
      "Send logs elsewhere",
    ).then(refresh);
  const simple = (order: string, title: string) => () => give({ order }, title).then(refresh);
  const what = target && [target.audit && "the audit", target.output && "the output of Cubes"];
  return section(
    "Logs on another server",
    target
      ? facts([
          ["Gets them", target.about],
          ["What", (what || []).filter(Boolean).join(" and ")],
          ["Latest", sent ? moment(sent) : "nothing yet"],
        ])
      : element(
          "p",
          { class: "quiet" },
          "Logs only lie on this server. Whoever is root here could replace them. A copy elsewhere shows that.",
        ),
    failure ? notice("warn", `They could not be sent: ${failure}.`) : null,
    target
      ? element(
          "div",
          { class: "buttons left" },
          button("Send one entry", simple("testForwarding", "Send one entry")),
          button("Do not send logs any more", simple("endForwarding", "End"), "danger"),
        )
      : null,
    extra(
      target ? "Choose another server" : "Send logs elsewhere",
      "Look at the receiver",
      [
        address.whole,
        shape.whole,
        account.whole,
        password.whole,
        certificate.whole,
        audit.whole,
        output.whole,
      ],
      send,
    ),
  );
}
