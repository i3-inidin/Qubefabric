// The key management service that wraps the keys of volumes.

import { give } from "./orders.js";
import { area, button, choice, element, extra, facts, field, section } from "./page.js";
import { type Overview, text } from "./server.js";

/** What a field is called at this provider, an example and an explanation. */
type Words = [label: string, example: string, hint: string];

interface Provider {
  title: string;
  address?: Words;
  key: Words;
  realm?: Words;
  account?: Words;
  secret?: Words;
  /** What has to happen there before. */
  before: string;
  /** Whether its certificate has to be given. */
  certificate: boolean;
}

const PROVIDERS: Record<string, Provider> = {
  openbao: {
    title: "OpenBao or Vault, run by yourself",
    address: ["Address", "https://kms.example.org:8200", ""],
    key: ["Name of the key", "server-1", "With the path of the engine before it if that is not transit"],
    realm: ["Namespace", "", "Only if the KMS has any"],
    account: ["Path for signing in", "cert", "Only if it is not cert"],
    before: "The KMS has to accept the certificate of this server first. It proves itself with it.",
    certificate: true,
  },
  aws: {
    title: "AWS KMS",
    key: ["Key", "alias/server-1", "An alias, the ID or the ARN. A symmetric key"],
    realm: ["Region", "eu-central-1", ""],
    account: ["Access key ID", "AKIA…", "Of a user who may only kms:Encrypt and kms:Decrypt"],
    secret: ["Secret access key", "", ""],
    before: "Create a symmetric key and a user who may encrypt and decrypt with it.",
    certificate: false,
  },
  azure: {
    title: "Azure Key Vault",
    address: ["Address of the vault", "https://name.vault.azure.net", ""],
    key: ["Name of the key", "server-1", "An RSA key"],
    realm: ["Tenant", "", "The ID of the directory"],
    account: ["Application", "", "The ID of the client"],
    secret: ["Client secret", "", ""],
    before:
      "Create an RSA key and an application that may wrap and unwrap with it. " +
      "RSA does not withstand quantum computers.",
    certificate: false,
  },
  google: {
    title: "Google Cloud KMS",
    key: ["Key", "projects/…/locations/…/keyRings/…/cryptoKeys/…", "For symmetric encryption"],
    before: "Create a key and a service account that may encrypt and decrypt with it.",
    certificate: false,
  },
};

/** The fields for this provider, and the order they make. */
function fields(name: string, overview: Overview) {
  const provider = PROVIDERS[name]!;
  const current = overview.server.kms?.provider === name ? overview.server.kms : null;
  const line = (words: Words | undefined, value = "", required = true, type = "text") => {
    if (!words) return null;
    const [label, placeholder, hint] = words;
    const made = field(label, { type, placeholder, value }, hint);
    made.input.required = required;
    return made;
  };
  const kept = current ? "Empty: the one from before" : "";
  const address = line(provider.address, current?.address, true, "url");
  const key = line(provider.key, current?.key);
  const realm = line(provider.realm, current?.realm, name !== "openbao");
  const account = line(provider.account, current?.account, name !== "openbao");
  const [label, placeholder] = provider.secret ?? ["", ""];
  const secret = line(provider.secret && [label, placeholder, kept], "", !current, "password");
  const file =
    name === "google"
      ? area("File of the service account", 5, '{ "type": "service_account", …', kept)
      : null;
  if (file) file.input.required = !current;
  const authority = area(
    "Certificate of the KMS",
    5,
    "-----BEGIN …",
    provider.certificate ? "" : "Only if this server would not trust it otherwise",
  );
  authority.input.required = provider.certificate;
  const all = [address, realm, account, key, secret, file, authority];
  return {
    parts: [
      element("p", { class: "quiet all" }, provider.before),
      ...all.flatMap((made) => (made ? [made.whole] : [])),
    ],
    order: () => ({
      order: "setKms",
      provider: name,
      address: address?.input.value.trim() ?? "",
      authority: authority.input.value,
      key: key?.input.value.trim() ?? "",
      realm: realm?.input.value.trim() ?? "",
      account: account?.input.value.trim() ?? "",
      secret: (secret ?? file)?.input.value ?? "",
    }),
  };
}

/** Shows the connection and lets people change it. */
export function kmsSection(overview: Overview, refresh: () => void): HTMLElement {
  const current = overview.server.kms;
  const answer = element("pre", {});
  const options = Object.entries(PROVIDERS).map(([name, { title }]): [string, string] => [name, title]);
  const provider = choice("Who runs the KMS", options, current?.provider ?? "openbao");
  const place = element("div", { class: "fields all" });
  let shown = fields(provider.input.value, overview);
  const show = () => {
    shown = fields(provider.input.value, overview);
    place.replaceChildren(...shown.parts);
  };
  provider.input.addEventListener("change", show);
  show();
  const ask = (question: string) => async () => {
    answer.textContent = "Asking …";
    answer.textContent = await text({ ask: question }).catch((error: Error) => error.message);
  };
  const details: [string, string][] = current
    ? [
        ["KMS", current.title],
        ["Address", current.address],
        ["Key", current.key],
      ]
    : [];
  return section(
    "Key management service",
    current
      ? facts(details)
      : element("p", { class: "quiet" }, "Not connected. Cubes with volumes cannot start."),
    element(
      "div",
      { class: "buttons left" },
      current ? button("Try the connection", ask("kms"), "plain") : null,
      button("Show the certificate of this server", ask("kmsCertificate"), "plain"),
    ),
    answer,
    extra(
      current ? "Change the connection" : "Connect",
      "Look at what will happen",
      [provider.whole, place],
      () => give(shown.order(), "Connect to a KMS").then(refresh),
    ),
  );
}
