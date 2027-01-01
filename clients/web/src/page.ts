// Builds parts of a page. Text always stays text: nothing from the server is
// ever read as HTML.

type Child = Node | string | null | undefined | false;
type Attributes = Record<string, string | number | boolean | ((event: Event) => unknown)>;

/** Creates an element. Functions become event handlers. */
export function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attributes: Attributes = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const made = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (typeof value === "function") made.addEventListener(name, value);
    else if (value === true) made.setAttribute(name, "");
    else if (value !== false) made.setAttribute(name, String(value));
  }
  made.append(...children.filter((child): child is Node | string => Boolean(child)));
  return made;
}

/** A button. Until its work is done it cannot be pressed again. */
export function button(label: string, work: () => unknown, look = ""): HTMLButtonElement {
  const made = element("button", { type: "button", class: look }, label);
  made.addEventListener("click", async () => {
    made.disabled = true;
    try {
      await work();
    } catch (error) {
      tell(error);
    } finally {
      made.disabled = false;
    }
  });
  return made;
}

/** A titled part of a page. */
export function section(title: string, ...children: Child[]): HTMLElement {
  return element("section", {}, element("h2", {}, title), ...children);
}

/** A part that is opened when needed, with a form in it. */
export function extra(
  title: string,
  label: string,
  inputs: Child[],
  work: () => unknown,
): HTMLElement {
  const form = element("form", { class: "fields" }, ...inputs);
  const send = button(label, () => (form.reportValidity() ? work() : undefined));
  form.addEventListener("submit", (event) => event.preventDefault());
  form.append(element("div", { class: "all" }, send));
  return element("details", {}, element("summary", {}, title), form);
}

/** Names and values below each other. Values that are missing are left out. */
export function facts(rows: [string, Child][]): HTMLElement {
  const known = rows.filter(([, value]) => value);
  return element(
    "dl",
    {},
    ...known.flatMap(([name, value]) => [element("dt", {}, name), element("dd", {}, value)]),
  );
}

/** A table, or a sentence if there is nothing to show. */
export function table(heads: string[], rows: Child[][], empty: string): HTMLElement {
  if (rows.length === 0) return element("p", { class: "quiet" }, empty);
  const cells = (row: Child[]) =>
    row.map((cell, index) => element("td", { "data-head": heads[index] ?? "" }, cell));
  return element(
    "div",
    { class: "wide" },
    element(
      "table",
      {},
      element("thead", {}, element("tr", {}, ...heads.map((head) => element("th", {}, head)))),
      element("tbody", {}, ...rows.map((row) => element("tr", {}, ...cells(row)))),
    ),
  );
}

/** A state with a color. The word says the same, for those who see no color. */
export function badge(word: string, tone: string): HTMLElement {
  return element("span", { class: `badge ${tone}` }, word);
}

/** An important message inside of a page. */
export function notice(tone: string, ...children: Child[]): HTMLElement {
  return element("div", { class: `notice ${tone}`, role: "status" }, ...children);
}

/** An input with its name and an explanation. */
export function field(
  label: string,
  attributes: Attributes,
  hint = "",
): { whole: HTMLElement; input: HTMLInputElement } {
  const input = element("input", { autocomplete: "off", spellcheck: "false", ...attributes });
  const explanation = hint ? element("span", { class: "hint" }, hint) : null;
  return { whole: element("label", {}, element("span", {}, label), input, explanation), input };
}

/** A list to choose one of. */
export function choice(label: string, options: [string, string][], value: string, hint = "") {
  const input = element(
    "select",
    {},
    ...options.map(([value, words]) => element("option", { value }, words)),
  );
  input.value = value;
  const whole = element(
    "label",
    {},
    element("span", {}, label),
    input,
    hint ? element("span", { class: "hint" }, hint) : null,
  );
  return { whole, input };
}

/** An input for many lines. */
export function area(
  label: string,
  rows: number,
  placeholder = "",
  hint = "",
): { whole: HTMLElement; input: HTMLTextAreaElement } {
  const input = element("textarea", { rows, required: true, spellcheck: "false", placeholder });
  const explanation = hint ? element("span", { class: "hint" }, hint) : null;
  const name = element("span", {}, label);
  return { whole: element("label", { class: "all" }, name, input, explanation), input };
}

let inform: (error: unknown) => void = () => {};

/** Decides where messages about failures go. */
export function informWith(show: (error: unknown) => void): void {
  inform = show;
}

/** Shows a failure. */
export function tell(error: unknown): void {
  inform(error);
}
