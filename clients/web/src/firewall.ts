// The firewall of the server, and stricter settings. All of it is off at first.

import { type Order, give } from "./orders.js";
import { button, choice, element, extra, facts, field, notice, section } from "./page.js";
import type { Overview } from "./server.js";

/** One of its pages. */
export function firewallPage(sub: string, { server }: Overview, refresh: () => void): Node[] {
  const { guard } = server;
  const change = (order: Order, title: string) => () => give(order, title).then(refresh);
  const managers = field(
    "Who reaches SSH and this interface",
    { value: guard.managers, placeholder: "203.0.113.0/24" },
    "Networks with commas between them. Empty: everybody",
  );
  const more = field(
    "Further ports",
    { value: guard.more, placeholder: "5432, 51820/udp" },
    "For programs that are not Cubes. 5432@203.0.113.0/24 only lets this network in",
  );
  const set = () =>
    change(
      {
        order: "setFirewall",
        state: "on",
        managers: managers.input.value.trim(),
        more: more.input.value.trim(),
      },
      "Firewall",
    )();
  const off = change(
    { order: "setFirewall", state: "off", managers: guard.managers, more: guard.more },
    "Firewall",
  );
  const passwords = choice(
    "Passwords for SSH",
    [
      ["allowed", "As the server decides itself"],
      ["refused", "Refuse them, only keys count"],
    ],
    guard.passwords === false ? "refused" : "allowed",
    guard.keys ? "Somebody has a key already" : "Nobody has a key yet. Add one first: ssh-copy-id",
  );
  const kernel = choice(
    "Kernel",
    [
      ["usual", "As the system comes"],
      ["strict", "Strict"],
    ],
    guard.strict ? "strict" : "usual",
  );
  const harden = () =>
    change(
      { order: "hardenServer", passwords: passwords.input.value, kernel: kernel.input.value },
      "Stricter settings",
    )();
  return [
    element("h1", {}, "Firewall"),
    guard.secondsLeft !== null
      ? notice(
          "warn",
          `The firewall is only being tried for ${guard.secondsLeft} more seconds. Open a second SSH connection now. If that works, confirm it. `,
          button("I still get in, keep it", change({ order: "keepFirewall" }, "Keep the firewall")),
        )
      : "",
    sub === "strict"
      ? section(
          "Stricter settings",
          facts([
            [
              "Passwords for SSH",
              guard.passwords === null ? "no SSH here" : guard.passwords ? "accepted" : "refused",
            ],
            ["Kernel", guard.strict ? "strict" : "as the system comes"],
          ]),
          extra("Choose them", "Look at the settings", [passwords.whole, kernel.whole], harden),
        )
      : section(
          "What gets into this server",
          element(
            "p",
            { class: "quiet" },
            guard.on
              ? "Only what Qubefabric and SSH need, and the ports below. Ports that you open for Cubes are added by themselves."
              : "It is off. Every program of this server that listens can be reached, unless something else prevents that.",
          ),
          guard.on
            ? facts([
                ["SSH and this interface", guard.managers || "everybody"],
                ["Further ports", guard.more || "none"],
              ])
            : null,
          extra(
            guard.on ? "Change it" : "Turn it on",
            "Look at the firewall",
            [managers.whole, more.whole],
            set,
          ),
          guard.on
            ? element("div", { class: "buttons left" }, button("Turn it off", off, "danger"))
            : null,
        ),
  ].filter((part): part is HTMLElement => part !== "");
}
