// Builds parts of a page. Text always stays text: nothing from the server is
// ever read as HTML.
/** Creates an element. Functions become event handlers. */
export function element(tag, attributes = {}, ...children) {
    const made = document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) {
        if (typeof value === "function")
            made.addEventListener(name, value);
        else if (value === true)
            made.setAttribute(name, "");
        else if (value !== false)
            made.setAttribute(name, String(value));
    }
    made.append(...children.filter((child) => Boolean(child)));
    return made;
}
/** A button. Until its work is done it cannot be pressed again. */
export function button(label, work, look = "") {
    const made = element("button", { type: "button", class: look }, label);
    made.addEventListener("click", async () => {
        made.disabled = true;
        try {
            await work();
        }
        catch (error) {
            tell(error);
        }
        finally {
            made.disabled = false;
        }
    });
    return made;
}
/** A titled part of a page. */
export function section(title, ...children) {
    return element("section", {}, element("h2", {}, title), ...children);
}
/** A part that is opened when needed, with a form in it. */
export function extra(title, label, inputs, work) {
    const form = element("form", { class: "fields" }, ...inputs);
    const send = button(label, () => (form.reportValidity() ? work() : undefined));
    form.addEventListener("submit", (event) => event.preventDefault());
    form.append(element("div", { class: "all" }, send));
    return element("details", {}, element("summary", {}, title), form);
}
/** Names and values below each other. Values that are missing are left out. */
export function facts(rows) {
    const known = rows.filter(([, value]) => value);
    return element("dl", {}, ...known.flatMap(([name, value]) => [element("dt", {}, name), element("dd", {}, value)]));
}
/** A table, or a sentence if there is nothing to show. */
export function table(heads, rows, empty) {
    if (rows.length === 0)
        return element("p", { class: "quiet" }, empty);
    const cells = (row) => row.map((cell, index) => element("td", { "data-head": heads[index] ?? "" }, cell));
    return element("div", { class: "wide" }, element("table", {}, element("thead", {}, element("tr", {}, ...heads.map((head) => element("th", {}, head)))), element("tbody", {}, ...rows.map((row) => element("tr", {}, ...cells(row))))));
}
/** A state with a color. The word says the same, for those who see no color. */
export function badge(word, tone) {
    return element("span", { class: `badge ${tone}` }, word);
}
/** An important message inside of a page. */
export function notice(tone, ...children) {
    return element("div", { class: `notice ${tone}`, role: "status" }, ...children);
}
/** An input with its name and an explanation. */
export function field(label, attributes, hint = "") {
    const input = element("input", { autocomplete: "off", spellcheck: "false", ...attributes });
    const explanation = hint ? element("span", { class: "hint" }, hint) : null;
    return { whole: element("label", {}, element("span", {}, label), input, explanation), input };
}
/** A list to choose one of. */
export function choice(label, options, value, hint = "") {
    const input = element("select", {}, ...options.map(([value, words]) => element("option", { value }, words)));
    input.value = value;
    const whole = element("label", {}, element("span", {}, label), input, hint ? element("span", { class: "hint" }, hint) : null);
    return { whole, input };
}
/** An input for many lines. */
export function area(label, rows, placeholder = "", hint = "") {
    const input = element("textarea", { rows, required: true, spellcheck: "false", placeholder });
    const explanation = hint ? element("span", { class: "hint" }, hint) : null;
    const name = element("span", {}, label);
    return { whole: element("label", { class: "all" }, name, input, explanation), input };
}
let inform = () => { };
/** Decides where messages about failures go. */
export function informWith(show) {
    inform = show;
}
/** Shows a failure. */
export function tell(error) {
    inform(error);
}
