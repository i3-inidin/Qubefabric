// The identity service that vouches for people, and whom it lets in.

import { boxes } from "./choice.js";
import { moment } from "./format.js";
import { give } from "./orders.js";
import { area, button, choice, element, extra, facts, field, section, table } from "./page.js";
import type { Overview } from "./server.js";

function connection({ server }: Overview, refresh: () => void): HTMLElement {
  const { service, places } = server.external;
  const line = (label: string, value: string, hint: string, required = false) =>
    field(label, { value, required }, hint);
  const issuer = field(
    "Address of the service",
    { type: "url", required: true, value: service?.issuer ?? "", placeholder: "https://id.example.org/realms/one" },
    "The issuer, exactly as it names itself",
  );
  const client = line("Name of this server there", service?.client ?? "", "The client ID", true);
  const secret = field(
    "Secret",
    { type: "password", autocomplete: "off" },
    service ? "Empty: the one from before" : "Empty if the service needs none",
  );
  const scopes = line("Asks for", service?.scopes ?? "openid profile email", "Scopes. Some services want groups here as well");
  const claim = line("Field with the groups", service?.claim ?? "groups", "The claim in its answer");
  const minutes = field(
    "Longest session in minutes",
    { type: "number", min: 5, max: 480, value: service?.minutes ?? 60, required: true },
    "Then the service says anew who still belongs to a group",
  );
  const dated = choice(
    "Confirming changes",
    [
      ["on", "Only if the service says that somebody has just proven themselves"],
      ["off", "Trust the service without that"],
    ],
    service?.dated === false ? "off" : "on",
    "The first one needs auth_time in its answer",
  );
  const authority = area(
    "Certificate of the service",
    4,
    "-----BEGIN …",
    "Only if this server would not trust it otherwise",
  );
  authority.input.value = service?.authority ?? "";
  authority.input.defaultValue = authority.input.value;
  const parts = [issuer, client, secret, scopes, claim, minutes, dated, authority];
  const save = () => {
    const order = {
      order: "setExternal",
      issuer: issuer.input.value.trim(),
      client: client.input.value.trim(),
      secret: secret.input.value,
      scopes: scopes.input.value.trim(),
      claim: claim.input.value.trim(),
      minutes: minutes.input.valueAsNumber,
      dated: dated.input.value === "on",
      authority: authority.input.value,
    };
    return give(order, "Connect to an identity service").then(refresh);
  };
  const allow = element(
    "p",
    { class: "quiet all" },
    "Create an application for websites there and allow this way back: ",
    ...places.flatMap((place, index) => [index ? " and " : "", element("code", {}, place)]),
  );
  return extra(
    service ? "Change the connection" : "Connect",
    "Look at what will happen",
    [allow, ...parts.map(({ whole }) => whole)],
    save,
  );
}

function groups({ server }: Overview, refresh: () => void, meanings: Record<string, string>) {
  const { service } = server.external;
  if (!service) return [];
  const remove = (group: string) => () =>
    give({ order: "removeGroup", group }, `No longer let ${group} in`).then(refresh);
  const rows = service.groups.map(({ name, roles }) => [
    name,
    roles.join(", ") || "none, can only look",
    button("Remove", remove(name), "danger"),
  ]);
  const name = field("Name of the group", { required: true }, "Exactly as the service writes it. Some send an ID");
  const { whole, chosen } = boxes(meanings, []);
  const save = () => {
    const order = { order: "setGroup", group: name.input.value.trim(), roles: chosen() };
    return give(order, `Let ${order.group} in`).then(refresh);
  };
  return [
    table(["Group", "Roles", ""], rows, "No group is let in."),
    extra("Let a group in, or change its roles", "Look at what will happen", [name.whole, whole], save),
  ];
}

function waiting({ server }: Overview, refresh: () => void, meanings: Record<string, string>) {
  const { service, waiting } = server.external;
  if (!service || waiting.length === 0) return [];
  const who = choice(
    "Person",
    waiting.map(({ subject, name }): [string, string] => [subject, `${name} (${subject})`]),
    waiting[0]?.subject ?? "",
  );
  const account = field("Account", { required: true }, "A new name, or the account this person has already");
  const { whole, chosen } = boxes(meanings, []);
  const save = () => {
    const order = {
      order: "letIn",
      subject: who.input.value,
      account: account.input.value.trim(),
      roles: chosen(),
    };
    return give(order, `Let ${order.account} in`).then(refresh);
  };
  return [
    table(
      ["Have tried to sign in", "Name at the service", "When"],
      waiting.map(({ name, subject, at }) => [name, subject, moment(at)]),
      "",
    ),
    extra("Let one of them in", "Look at what will happen", [who.whole, account.whole, whole], save),
  ];
}

/** Which service vouches for people, and for whom. */
export function externalSection(
  overview: Overview,
  refresh: () => void,
  meanings: Record<string, string>,
): HTMLElement {
  const { service } = overview.server.external;
  const end = () => give({ order: "endExternal" }, "End sign-in through the service").then(refresh);
  return section(
    "Identity service",
    element(
      "p",
      { class: "quiet" },
      "Optional. Lets people sign in with the account they have elsewhere, for example in Microsoft Entra ID, " +
        "Keycloak or Authentik. Personal keys and passkeys always work without it.",
    ),
    service
      ? facts([
          ["Service", service.issuer],
          ["As", service.client],
          ["Session", `at most ${service.minutes} min`],
        ])
      : null,
    service ? element("div", { class: "buttons left" }, button("End this", end, "danger")) : null,
    connection(overview, refresh),
    ...groups(overview, refresh, meanings),
    ...waiting(overview, refresh, meanings),
  );
}
