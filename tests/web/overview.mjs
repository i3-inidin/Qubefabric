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
      await page.sees("Key management service");
      const closed = await page.run(() =>
        document.querySelector("header.sidebar .menu-toggle")?.ariaExpanded === "false" &&
        !document.querySelector('header.sidebar nav a[href="#storage"]').checkVisibility(),
      );
      if (!closed) throw new Error("the menu is still open");
    } finally {
      await page.call("Emulation.clearDeviceMetricsOverride");
    }
  });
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
    await page.sees("Last 24 hours");
    await page.sees("hello page, good morning, 32 letters");
  });
}
