// Where this web interface is reached from the internet.

import { form } from "./choice.js";
import type { Order } from "./orders.js";
import { button, element, field, section } from "./page.js";
import type { Overview } from "./server.js";
import { origin, state } from "./sites.js";

type Change = (order: Order, title: string) => Promise<void>;

/** The part of the page about the internet. */
export function addressSection({ server }: Overview, change: Change): HTMLElement {
  const present = server.address;
  const name = field(
    "Name",
    { required: true, placeholder: "qubefabric.example.org" },
    "It has to lead to this server. Passkeys are bound to it.",
  );
  const proof = origin();
  const open = async () => {
    const order = {
      order: "setAddress",
      name: name.input.value.trim(),
      ...(await proof.read()),
    };
    await change(order, "Open the web interface to the internet");
  };
  const again = () =>
    change(
      { order: "setAddress", name: present?.name, certificate: "", key: "" },
      "Fetch a certificate",
    );
  const close = () => change({ order: "clearAddress" }, "Close the web interface to the internet");
  const now = present
    ? [
        element("p", {}, element("a", { href: present.origin, rel: "noreferrer" }, present.origin)),
        state({ ...present, problem: null }),
        element(
          "div",
          { class: "buttons left" },
          present.automatic ? button("Fetch a new certificate now", again, "plain") : null,
          button("Close", close, "danger"),
        ),
      ]
    : [element("p", { class: "quiet" }, "It is only reached through a tunnel to this server.")];
  return section(
    "This web interface",
    ...now,
    element(
      "details",
      {},
      element("summary", {}, present ? "Use another address" : "Open it to the internet"),
      form("Open", open, name.whole, ...proof.parts),
    ),
  );
}
