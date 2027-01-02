// The same links form a sidebar, a narrow rail or a menu above the page.

import { type Icon, icon } from "./icons.js";
import { links, menuOf } from "./menus.js";
import { hasIssue } from "./overview.js";
import { button, element } from "./page.js";
import type { Overview } from "./server.js";
import { endRole } from "./users.js";

const GROUPS = [
  ["Resources", "Cubes", "Images", "Storage", "Backups"],
  ["Network", "Connections", "Ingress", "Egress", "Firewall"],
  ["System", "Alerts", "Updates", "Logs", "Users"],
] as const;

/** Pages that belong to Cubes. */
const CUBE_PAGES = ["cube", "create", "change", "template", "docker", "adapt", "screen"];

/** The account at the edge of every page, with a menu. Nobody should forget what they may do. */
function profile(
  overview: Overview | null,
  current: boolean,
  refresh: () => void,
  leave: () => void,
): HTMLDetailsElement {
  const name = overview?.me.account ?? "Account";
  const active = overview?.me.roles.filter(({ minutesLeft }) => minutesLeft !== null) ?? [];
  const single = active.length === 1 ? active[0] : undefined;
  const label = single ? `${single.name} · ${single.minutesLeft} min` : `${active.length} roles active`;
  const title = `Your account: ${name}${active.length ? `. Active roles: ${label}` : ""}`;
  const rows = active.map(({ name, minutesLeft }) =>
    element(
      "li",
      {},
      element("span", {}, name, element("span", { class: "hint" }, `${minutesLeft} min left`)),
      button("End", () => endRole(name).then(refresh), "plain"),
    ),
  );
  const menu = element(
    "details",
    { class: "profile" },
    element(
      "summary",
      {
        title,
        "aria-label": title,
        "data-initial": Array.from(name)[0]?.toUpperCase() ?? "",
        ...(active.length ? { "data-count": active.length } : {}),
        ...(current ? { "aria-current": "page" } : {}),
      },
      element("span", { class: "account-name" }, name),
      active.length > 0 && element("span", { class: "account-roles" }, label),
      icon("up"),
    ),
    element(
      "div",
      {},
      ...links("account", "-", menuOf("account", overview)).map((link, place) => {
        if (place === 0) link.textContent = "Account";
        return link;
      }),
      rows.length > 0 && element("h3", {}, "Active roles"),
      rows.length > 0 && element("ul", {}, ...rows),
      rows.length > 1 && button("End all", () => endRole(null).then(refresh), "plain"),
      button("Sign out", leave, "plain"),
    ),
  );
  opensByItself(menu);
  return menu;
}

/** With a mouse, it opens as soon as the mouse is there. A click keeps it open. */
function opensByItself(menu: HTMLDetailsElement): void {
  let kept = false;
  let end = 0;
  // A page that changes below a resting mouse does not count as coming here.
  menu.addEventListener("pointermove", ({ pointerType, movementX, movementY }) => {
    clearTimeout(end);
    if (pointerType !== "mouse" || menu.open || !(movementX || movementY)) return;
    kept = false;
    menu.open = true;
  });
  menu.addEventListener("pointerleave", () => {
    clearTimeout(end);
    end = setTimeout(() => {
      if (!kept && !menu.contains(document.activeElement)) menu.open = false;
    }, 300);
  });
  menu.addEventListener("click", ({ target }) => {
    if (!(target instanceof Element)) return;
    if (target.closest("a")) menu.open = false;
  });
  menu.querySelector("summary")?.addEventListener("click", (event) => {
    if (!menu.open || kept) {
      kept = !menu.open;
      return;
    }
    // It has only just opened by itself.
    event.preventDefault();
    kept = true;
  });
}

document.addEventListener("click", ({ target }) => {
  const menu = document.querySelector<HTMLDetailsElement>(".profile[open]");
  if (menu && target instanceof Node && !menu.contains(target)) menu.open = false;
});

/** `sub` is the sub page that is open. */
export function navigation(
  page: string,
  sub: string,
  overview: Overview | null,
  refresh: () => void,
  leave: () => void,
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
      : label === "Users"
        ? "User management"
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
      element("span", {}, label === "Users" ? "User management" : label),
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
  const user = profile(overview, page === "account", refresh, leave);
  const place = `${page}/${sub}`;
  const header = element("header", { class: "sidebar", "data-place": place }, menu, brand, pages, user);
  const expanded = () => menu.getAttribute("aria-expanded") === "true";
  const setMenu = (open: boolean) => {
    menu.setAttribute("aria-expanded", String(open));
    menu.replaceChildren(icon(open ? "close" : "menu"));
    if (open) user.open = false;
  };
  menu.addEventListener("click", () => setMenu(!expanded()));
  header.addEventListener("click", (event) => {
    if (event.target instanceof Element && event.target.closest("a, summary") && expanded()) setMenu(false);
  });
  header.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    if (user.open) {
      user.open = false;
      user.querySelector("summary")?.focus();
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
