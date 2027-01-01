// Asks a language model about this server. It may suggest a change, which then takes
// the same way as any other.

import { moment } from "./format.js";
import { give, type Order } from "./orders.js";
import { area, button, choice, element, extra, facts, field, notice, section } from "./page.js";
import { data, type Overview, text } from "./server.js";

/** A question and what became of it. */
interface Turn {
  at: number;
  question: string;
  cube: string;
  answer: string | null;
  /** The order as JSON, its fields in the order of the protocol. */
  proposal: string | null;
  failure: string | null;
}

interface Talk {
  model: { address: string; name: string; authority: string; own: boolean } | null;
  busy: boolean;
  turns: Turn[];
}

/** Names an order like the page where it usually is. */
function name(order: Order): string {
  const { cube, from, to, port } = order as Record<string, string>;
  const names: Record<string, string> = {
    allow: `Allow ${from} to reach ${to} at ${port}`,
    withdraw: `No longer allow ${from} to reach ${to} at ${port}`,
    allowInternet: `Allow ${cube} to reach ${to}`,
    withdrawInternet: `No longer allow ${cube} to reach ${to}`,
    stopCube: `Stop ${cube}`,
    revertCube: `Return ${cube} to its former version`,
    installNewest: `Update ${cube}`,
    confineCube: `Cut ${cube} off`,
    checkImages: "Check images",
    backUp: "Back up now",
  };
  return names[order.order] ?? order.order;
}

function shown(turn: Turn, refresh: () => void): HTMLElement {
  const order = turn.proposal ? (JSON.parse(turn.proposal) as Order) : null;
  const suggestion = order
    ? notice(
        "",
        element("p", {}, `It suggests: ${name(order)}`),
        button("Look at what will happen", () => give(order, name(order)).then(refresh)),
      )
    : null;
  const waits = turn.failure === null && turn.answer === null;
  return element(
    "div",
    { class: "turn" },
    element("h3", {}, turn.question),
    element("p", { class: "quiet" }, [moment(turn.at), turn.cube].filter(Boolean).join(" · ")),
    waits
      ? notice(
          "busy",
          "It is thinking about it … ",
          button("Do not wait", () => text({ ask: "cancelAnswer" }).then(refresh), "plain"),
        )
      : null,
    turn.failure === null ? null : notice("bad", turn.failure),
    turn.answer === null ? null : element("div", { class: "answer" }, turn.answer),
    suggestion,
  );
}

function ask(overview: Overview, { model, busy, turns }: Talk, refresh: () => void): HTMLElement {
  const question = area("Question", 3, "Why does web not reach db?");
  const cubes = overview.server.cubes.map(({ name }): [string, string] => [name, name]);
  const last = turns.at(-1)?.cube ?? "";
  const about = choice(
    "About",
    [["", "the server as a whole"], ...cubes],
    cubes.some(([name]) => name === last) ? last : "",
    "It learns more about this one",
  );
  const box = element("input", { type: "checkbox" });
  const output = element(
    "label",
    { class: "check all" },
    box,
    element(
      "span",
      {},
      "Let it read what this Cube has written",
      element("span", { class: "hint" }, "The latest 80 lines. They can contain data of your users"),
    ),
  );
  const form = element(
    "form",
    { class: "fields" },
    question.whole,
    about.whole,
    model?.own ? output : null,
  );
  form.addEventListener("submit", (event) => event.preventDefault());
  const send = async () => {
    if (!form.reportValidity()) return;
    await text({
      ask: "ask",
      question: question.input.value,
      cube: about.input.value,
      output: box.checked && about.input.value !== "",
    });
    form.reset();
    refresh();
  };
  const forget = () => text({ ask: "forgetAnswers" }).then(refresh);
  return section(
    "Ask",
    element(
      "p",
      { class: "quiet" },
      "It sees the state of this server, but no settings of Cubes and no secrets. It cannot change anything. What it says can be wrong.",
    ),
    form,
    element(
      "div",
      { class: "buttons left" },
      busy ? null : button("Ask", send),
      turns.length > 0 && !busy ? button("Delete all questions", forget, "plain") : null,
    ),
    ...[...turns].reverse().map((turn) => shown(turn, refresh)),
  );
}

function connection({ model }: Talk, refresh: () => void): HTMLElement {
  const address = field(
    "Address of the service",
    { type: "url", required: true, value: model?.address ?? "", placeholder: "https://api.example.org/v1" },
    "Its interface must be like that of OpenAI, as it is with most services and programs",
  );
  const named = field("Model", { required: true, value: model?.name ?? "" }, "Its name at the service");
  const key = field(
    "Key",
    { type: "password", autocomplete: "off" },
    model ? "Empty: the one from before" : "Empty if the service needs none",
  );
  const own = choice(
    "Run by",
    [
      ["other", "Somebody else"],
      ["own", "Me, on my own computers"],
    ],
    model?.own ? "own" : "other",
    "What Cubes have written is never sent to somebody else",
  );
  const authority = area(
    "Certificate of the service",
    4,
    "-----BEGIN …",
    "Only if this server would not trust it otherwise",
  );
  authority.input.required = false;
  authority.input.defaultValue = model?.authority ?? "";
  const save = () => {
    const order = {
      order: "setAssistant",
      address: address.input.value.trim(),
      name: named.input.value.trim(),
      key: key.input.value,
      authority: authority.input.value,
      own: own.input.value === "own",
    };
    return give(order, "Connect a language model").then(refresh);
  };
  const end = () => give({ order: "endAssistant" }, "Do without the assistant").then(refresh);
  return section(
    "Language model",
    model
      ? facts([
          ["Model", model.name],
          ["Address", model.address],
          ["Run by", model.own ? "you" : "somebody else. What it learns leaves your hands"],
        ])
      : element(
          "p",
          { class: "quiet" },
          "Optional. A language model explains what is going on here, and suggests changes that you decide about.",
        ),
    extra(
      model ? "Change it" : "Connect one",
      "Look at what will happen",
      [address, named, key, own, authority].map(({ whole }) => whole),
      save,
    ),
    model ? element("div", { class: "buttons left" }, button("Do without it", end, "danger")) : null,
  );
}

/** Questions and answers, or the model that gives them. */
export async function assistantPage(sub: string, overview: Overview, refresh: () => void): Promise<Node[]> {
  const talk = await data<Talk>({ ask: "assistant", data: true });
  const none = () =>
    section(
      "Questions",
      element(
        "p",
        { class: "quiet" },
        "Nobody answers yet. Connect a language model first, in the cloud or on your own computers.",
      ),
      element(
        "div",
        { class: "buttons left" },
        element("a", { href: "#assistant/model", class: "button" }, "Choose a language model"),
      ),
    );
  const part = sub ? connection(talk, refresh) : talk.model ? ask(overview, talk, refresh) : none();
  return [element("h1", {}, "Assistant"), part];
}
