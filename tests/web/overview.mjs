// Navigation and the list of Cubes, exercised by pages.mjs.
import { join } from "node:path";
import { eventually } from "./browser.mjs";

/** Try the narrow layout after signing in. */
export async function smallScreen({ page, step }) {
  await step("the small screen menu opens Storage and closes again", async () => {
    await page.call("Emulation.setDeviceMetricsOverride", { width: 375, height: 720, deviceScaleFactor: 1, mobile: true });
    try {
      const opened = await page.run(() => {
        const menu = document.querySelector("header.sidebar .menu-toggle");
        if (!menu?.checkVisibility() || menu.ariaExpanded !== "false") return false;
        menu.click();
        const link = document.querySelector('header.sidebar nav a[href="#storage"]');
        if (menu.ariaExpanded !== "true" || !link?.checkVisibility()) return false;
        link.click();
        return true;
      });
      if (!opened) throw new Error("Storage is missing from the small screen menu");
      await page.sees("There are no volumes.");
      const closed = await page.run(() =>
        document.querySelector("header.sidebar .menu-toggle")?.ariaExpanded === "false" &&
        !document.querySelector('header.sidebar nav a[href="#storage"]').checkVisibility(),
      );
      if (!closed) throw new Error("the menu is still open");
      const below = await page.run(() => {
        const link = document.querySelector('.tabs a[href="#storage/kms"]');
        const seen = link?.checkVisibility();
        link?.click();
        return seen;
      });
      if (!below) throw new Error("the pages below Storage are missing on the small screen");
      await page.sees("Key management service");
    } finally {
      await page.call("Emulation.clearDeviceMetricsOverride");
    }
  });
}

/** Opens all pages that the navigation names, and all pages below them. */
export async function everywhere({ page, visit }) {
  const links = (where) =>
    page.run((where) => [...document.querySelectorAll(where)].map((one) => one.getAttribute("href").slice(1)), where);
  const open = async (place) => {
    await visit(place);
    await eventually(`the page ${place}`, () =>
      page.run((place) => {
        const [name, ...rest] = place.split("/");
        return document.querySelector("header").dataset.place === `${name}/${rest.join("/")}`;
      }, place),
    );
    const seen = await page.run(() => document.querySelector("main").innerText);
    if (/Try again|There is no such page/.test(seen)) throw new Error(`${place} does not open: ${seen}`);
  };
  const pages = [...(await links("#pages > a, #pages .nav-group > a")), "create", "account"];
  for (const place of pages.filter(Boolean)) {
    await open(place);
    const below = await links(".tabs a");
    if (below.length < 2) throw new Error(`${place} has no submenu`);
    for (const one of below.slice(1)) await open(one);
  }
  for (const one of ["usage", "output", "commands", "connections", "storage", "versions", "incident"]) {
    await open(`cube/web/${one}`);
  }
}

/** What the orders of a page depend on, as the page itself sees it. */
const substance = (page) =>
  page.run(async () => {
    const [{ substance }, { data }] = await Promise.all([import("/renew.js"), import("/server.js")]);
    return substance(await data({ ask: "overview" }));
  });

/** A page that looks again by itself must not be built anew, or it flickers. */
export async function stays({ page, visit }) {
  const places = ["", "cube/web", "cube/web/usage", "storage/folder", "storage/disks", "ingress/websites"];
  // A Cube may really have changed in the meantime. Then the page is looked at again.
  for (let index = 0, changes = 0; index < places.length; index += 1) {
    const place = places[index];
    await visit(place);
    await new Promise((done) => setTimeout(done, 1000));
    const before = await substance(page);
    await page.run(() => {
      // Every request begins with opening a channel.
      window.before ??= window.fetch;
      window.asked = 0;
      window.fetch = (...all) => {
        window.asked += 1;
        return window.before(...all);
      };
      const parts = [document.querySelector("header"), document.querySelector("header img")];
      window.parts = [...parts, ...document.querySelector("main").children];
      window.words = document.querySelector("main").innerText;
    });
    await eventually(`that ${place || "the first page"} looks again`, () => page.run(() => window.asked >= 2));
    await new Promise((done) => setTimeout(done, 1500));
    const gone = await page.run(() =>
      window.parts.filter((one) => !one.isConnected).map((one) => one.outerHTML.slice(0, 200)),
    );
    if (gone.length) {
      const now = await substance(page);
      const at = Math.max(0, [...now].findIndex((letter, index) => letter !== before[index]) - 60);
      const change = `${before.slice(at, at + 160)}\n  became\n${now.slice(at, at + 160)}`;
      changes += 1;
      if (now !== before && changes < 3 && !gone.some((one) => /^<(header|img)/.test(one))) {
        console.log(`        something has changed:\n${change}`);
        index -= 1;
        continue;
      }
      throw new Error(`${place || "the first page"} was built anew:\n${change}\n${gone.join("\n")}`);
    }
  }
  // What is measured is renewed all the same.
  await visit("");
  const uptime = () => page.run(() => document.querySelector(".cube-list")?.innerText);
  const first = await eventually("the list of Cubes", uptime);
  await eventually("a newer uptime", async () => (await uptime()) !== first);
}

/** The Cube named page is running and has written a greeting. */
export async function overview({ page, step, visit, pictures }) {
  await step("what it uses is measured", async () => {
    await visit("");
    await page.sees("Qubefabric version");
    await page.sees("free");
    const separate = await page.run(() => {
      const host = document.querySelector(".host-summary .host-name");
      const cubes = document.querySelector(".cube-list");
      const row = cubes?.querySelector('a.name[href="#cube/page"]')?.closest("tr");
      return host?.innerText.trim() && !cubes.contains(host) && row?.cells[1].innerText.trim() === "Cube";
    });
    if (!separate) throw new Error("the host and the Cube should be shown separately");
    const measured = () => page.run(() => {
      const row = document.querySelector('a.name[href="#cube/page"]')?.closest("tr");
      return row?.querySelector("td.memory")?.title.includes("of 512 MiB");
    });
    await eventually("the memory of page and its limit", measured);
    await page.press("6h");
    const changed = await page.run(() => document.querySelector('.host-period [aria-pressed="true"]')?.innerText);
    if (changed !== "6h") throw new Error("the host history did not change");
    await page.press("1h");
    await page.picture(join(pictures, "overview.png"));
  });
  await step("the output opens in the list and the details lead to the Cube", async () => {
    const opened = await page.run(() => {
      const row = document.querySelector('a.name[href="#cube/page"]').closest(".cube-row");
      const toggle = row.querySelector(".cube-toggle");
      if (toggle.ariaExpanded === "false") toggle.click();
      return toggle.ariaExpanded === "true" && row.querySelector(".cube-detail")?.checkVisibility();
    });
    if (!opened) throw new Error("the Cube did not open");
    await page.call("Emulation.setDeviceMetricsOverride", { width: 320, height: 720, deviceScaleFactor: 1, mobile: true });
    try {
      const fits = await page.run(() => {
        const row = document.querySelector('.cube-list a.name[href="#cube/page"]').closest("tr");
        const name = row.cells[0].getBoundingClientRect();
        const end = row.cells[6].getBoundingClientRect().right;
        return name.width >= 80 && Math.abs(row.getBoundingClientRect().right - end) < 2 &&
          document.documentElement.scrollWidth <= innerWidth;
      });
      if (!fits) throw new Error("the open Cube does not fit the narrow screen");
      const type = await page.run(() => {
        const cell = document.querySelector('.cube-list a.name[href="#cube/page"]').closest("td");
        return getComputedStyle(cell, "::after").content;
      });
      if (type !== '"Cube"') throw new Error(`the narrow screen does not name the type: ${type}`);
    } finally {
      await page.call("Emulation.clearDeviceMetricsOverride");
    }
    await page.press("View output");
    await page.sees("hello page, good morning, 32 letters");
    await page.press("Hide output");
    const hidden = await page.run(() => !document.querySelector(".quick-output")?.checkVisibility());
    if (!hidden) throw new Error("the output is still open");
    await page.press("Details");
    await page.press("Usage");
    await page.sees("Last 24 hours");
    await page.press("Output");
    await page.sees("hello page, good morning, 32 letters");
  });
}
