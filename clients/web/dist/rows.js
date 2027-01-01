// Lists in a form that can be extended.
import { button, element } from "./page.js";
/** A list of entries that can be extended. */
export function rows(label, before, one) {
    let all = [];
    const list = element("div", {});
    const add = (value) => {
        const row = one(value);
        const remove = button("Remove", () => {
            all = all.filter((other) => other !== row);
            whole.remove();
        }, "plain");
        const whole = element("div", { class: "row" }, row.whole, remove);
        all.push(row);
        list.append(whole);
    };
    for (const value of before)
        add(value);
    const more = button(label, () => add(), "plain");
    const whole = element("div", {}, list, more);
    return { whole, add, values: () => all.map((row) => row.value()) };
}
export function fields(...inputs) {
    return element("div", { class: "fields" }, ...inputs);
}
/** One argument per line, unless one of them could be misunderstood. */
export function show(command) {
    const plain = command.every((word) => word !== "" && !/^\s|\s$|\n/.test(word));
    return plain && !command[0]?.startsWith("[") ? command.join("\n") : JSON.stringify(command);
}
/** The other way round. */
export function read(command) {
    if (command.trimStart().startsWith("["))
        return JSON.parse(command);
    return command.split("\n").map((word) => word.trim()).filter(Boolean);
}
