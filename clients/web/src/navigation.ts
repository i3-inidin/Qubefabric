// The same links form a sidebar, a narrow rail or a menu above the page.

import { activeRoles } from "./account.js";
import { type Icon, icon } from "./icons.js";
import { links, menuOf } from "./menus.js";
import { hasIssue } from "./overview.js";
import { element } from "./page.js";
import type { Overview } from "./server.js";

const GROUPS = [
  ["Resources", "Cubes", "Images", "Storage", "Backups"],
  ["Network", "Connections", "Ingress", "Egress", "Firewall"],
  ["System", "Alerts", "Updates", "Logs"],
] as const;

/** Pages that belong to Cubes. */
const CUBE_PAGES = ["cube", "create", "change", "template", "docker", "adapt", "screen"];

function profile(overview: Overview | null, current: boolean, refresh: () => void): HTMLElement {
  const name = overview?.me.account ?? "Account";
  const account = element(
    "a",
    {
      class: "me",
      href: "#account",
      title: `Your account: ${name}`,
      "aria-label": `Your account: ${name}`,
      "data-initial": Array.from(name)[0]?.toUpperCase() ?? "",
      ...(current ? { "aria-current": "page" } : {}),
    },
    element("span", { class: "account-name" }, name),
  );
  const roles = overview && activeRoles(overview, refresh);
  return element("div", { class: "profile" }, account, roles);
}

/** `sub` is the sub page that is open. */
export function navigation(
  page: string,
  sub: string,
  overview: Overview | null,
  refresh: () => void,
): HTMLElement {
  const here = CUBE_PAGES.includes(page) ? "" : page;
  const issues = overview?.server.cubes.filter(hasIssue).length ?? 0;
  const deliveries = overview?.server.alerts.receivers.filter(({ failure }) => failure).length ?? 0;
  const failures = issues + deliveries;
  const link = (label: Icon) => {
    const target = label === "Cubes" ? "" : label.toLowerCase();
    const failed = label === "Alerts" && failures > 0;
    const hint = failed
      ? `Alerts: ${issues} affected ${issues === 1 ? "Cube" : "Cubes"}, ${deliveries} failed deliveries`
      : label;
    const entries = target === page && page ? menuOf(page, overview) : [];
    const main = element(
      "a",
      {
        href: `#${target}`,
        "aria-label": hint,
        ...(target === here ? { "aria-current": entries.length ? "true" : "page" } : {}),
        ...(failed ? { "data-failures": failures, title: hint } : {}),
      },
      icon(label),
      element("span", {}, label),
    );
    if (!entries.length) return [main];
    const below = { class: "submenu", role: "group", "aria-label": `Sub pages of ${label}` };
    return [main, element("div", below, ...links(page, sub, entries))];
  };
  const groups = GROUPS.map(([title, ...names]) =>
    element(
      "div",
      { class: "nav-group", role: "group", "aria-label": title },
      element("div", { class: "nav-heading", "aria-hidden": "true" }, title),
      ...names.flatMap(link),
    ),
  );
  const pages = element("nav", { id: "pages", "aria-label": "Pages" }, ...groups, ...link("Assistant"));
  const menu = element(
    "button",
    {
      type: "button",
      class: "menu-toggle",
      "aria-label": "Navigation",
      "aria-controls": "pages",
      "aria-expanded": "false",
    },
    icon("menu"),
  );
  const brand = element(
    "a",
    { href: "#", class: "brand", "aria-label": "Qubefabric" },
    element(
      "picture",
      {},
      element("source", { media: "(610px <= width <= 844px)", srcset: "/icon.svg" }),
      element("img", { src: "/brand.svg", alt: "Qubefabric" }),
    ),
  );
  const user = profile(overview, page === "account", refresh);
  const place = `${page}/${sub}`;
  const header = element("header", { class: "sidebar", "data-place": place }, menu, brand, pages, user);
  const roles = user.querySelector("details");
  const expanded = () => menu.getAttribute("aria-expanded") === "true";
  const setMenu = (open: boolean) => {
    menu.setAttribute("aria-expanded", String(open));
    menu.replaceChildren(icon(open ? "close" : "menu"));
    if (open && roles) roles.open = false;
  };
  menu.addEventListener("click", () => setMenu(!expanded()));
  header.addEventListener("click", (event) => {
    if (event.target instanceof Element && event.target.closest("a, summary") && expanded()) setMenu(false);
  });
  header.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    if (roles?.open) {
      roles.open = false;
      roles.querySelector("summary")?.focus();
    } else if (expanded()) {
      setMenu(false);
      menu.focus();
    }
  });
  // An automatic refresh should not send those on short screens back to the first link.
  const before = document.querySelector<HTMLElement>("header.sidebar");
  const top = before?.querySelector("nav")?.scrollTop ?? 0;
  requestAnimationFrame(() => {
    pages.scrollTop = top;
    if (before?.dataset.place === place) return;
    // Somewhere else, the whole submenu should be seen.
    const last = pages.querySelector(".submenu")?.getBoundingClientRect().bottom ?? 0;
    pages.scrollTop += Math.max(0, last - pages.getBoundingClientRect().bottom + 8);
  });
  return header;
}
