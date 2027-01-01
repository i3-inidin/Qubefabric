// Divides a long form into sheets, of which one is seen at a time. All of them belong
// to the same form, so nothing is lost on the way from one to the other.

import { element } from "./page.js";

/** A sheet: its name, and what is on it. */
export type Sheet = [name: string, parts: HTMLElement[]];

/** The names in a row, and the sheets below. */
export function sheets(label: string) {
  const names = element("div", { class: "tabs", role: "tablist", "aria-label": label });
  const panels = element("div", {});
  let all: { name: string; tab: HTMLButtonElement; panel: HTMLElement }[] = [];
  let chosen = "";

  const show = (name: string) => {
    chosen = name;
    for (const one of all) {
      const open = one.name === name;
      one.panel.hidden = !open;
      one.tab.setAttribute("aria-selected", String(open));
      one.tab.tabIndex = open ? 0 : -1;
    }
  };
  names.addEventListener("keydown", (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const place = all.findIndex(({ name }) => name === chosen);
    const next = all[(place + step + all.length) % all.length];
    if (!next) return;
    show(next.name);
    next.tab.focus();
  });
  /** Puts these sheets there. The one that is open stays open. */
  const set = (given: Sheet[]) => {
    all = given.map(([name, parts], index) => {
      const id = `sheet-${index}`;
      const tab = element("button", { type: "button", role: "tab", "aria-controls": id }, name);
      tab.addEventListener("click", () => show(name));
      return { name, tab, panel: element("div", { id, role: "tabpanel", "aria-label": name }, ...parts) };
    });
    names.replaceChildren(...all.map(({ tab }) => tab));
    panels.replaceChildren(...all.map(({ panel }) => panel));
    show(all.some(({ name }) => name === chosen) ? chosen : (all[0]?.name ?? ""));
  };
  /** Like `reportValidity`, but the sheet with the first wrong field is opened before. */
  const check = (form: HTMLFormElement): boolean => {
    const wrong = [...form.elements].find(
      (one) => one instanceof HTMLElement && "validity" in one && !(one.validity as ValidityState).valid,
    );
    const sheet = wrong && all.find(({ panel }) => panel.contains(wrong));
    if (sheet) show(sheet.name);
    return form.reportValidity();
  };
  return { names, panels, set, check };
}
