// The server and its current load, kept separate from the Cubes it runs.

import { usageCharts } from "./chart.js";
import { duration, size } from "./format.js";
import { icon } from "./icons.js";
import { badge, element } from "./page.js";
import type { Host, Overview } from "./server.js";

/** From this share on, a reading is marked. */
const HIGH = 0.8;

function metric(
  symbol: "cpu" | "ram" | "disk",
  title: string,
  value: string,
  note: string,
  graphic: HTMLElement,
  share = 0,
): HTMLElement {
  const high = share > HIGH;
  return element(
    "div",
    { class: `host-metric host-${symbol}${high ? " high" : ""}` },
    element("div", { class: "host-label" }, icon(symbol), title, high && badge("high", "warn")),
    element("div", { class: "host-value" }, value, note && element("small", {}, note)),
    graphic,
  );
}

function disk({ diskFreeMib: free, diskTotalMib: total }: Host): HTMLElement {
  if (free === null || !total || free > total) {
    const message = free === null ? "Unavailable" : `${size(free)} free`;
    return metric("disk", "Disk", "—", "", element("div", { class: "no-history" }, message));
  }
  const used = total - free;
  const bar = element("progress", { value: used, max: total, "aria-label": "Disk used" });
  const usage = element(
    "div",
    { class: "disk-usage" },
    bar,
    element(
      "div",
      {},
      element("span", {}, `${size(free)} free`),
      element("span", {}, `${Math.round((used / total) * 100)}% used`),
    ),
  );
  return metric("disk", "Disk", size(used), `/ ${size(total)}`, usage, used / total);
}

/** Place the time controls beside the host, above the three readings. */
export function hostSummary({ server: { host, halted } }: Overview): HTMLElement {
  const { period, processor, memory, history } = usageCharts(null, host.memoryTotalMib, true);
  const { cpuPercent, cores, memoryMib, memoryTotalMib, version } = host;
  const about = [host.system, host.seconds !== null && `Up ${duration(host.seconds)}`].filter(Boolean).join(" · ");
  const title = element(
    "div",
    { class: "host-title" },
    icon("server"),
    element("h2", { class: "host-name" }, host.name || "This server"),
    element("span", { class: "host-type" }, "Host"),
    element("span", { class: halted ? "host-halted" : "host-online" }, halted ? "Halted" : "Online"),
    about && element("span", { class: "host-about" }, about),
  );
  return element(
    "section",
    { class: "host-summary", "aria-label": "Host" },
    element("div", { class: "host-top" }, title, period),
    element(
      "div",
      { class: "host-stats" },
      metric(
        "cpu",
        "CPU",
        cpuPercent === null ? "—" : `${cpuPercent}%`,
        cores === 1 ? "1 core" : `${cores} cores`,
        processor,
        (cpuPercent ?? 0) / 100,
      ),
      metric(
        "ram",
        "Memory",
        memoryMib === null ? "—" : size(memoryMib),
        memoryTotalMib ? `/ ${size(memoryTotalMib)}` : "",
        memory,
        memoryTotalMib ? (memoryMib ?? 0) / memoryTotalMib : 0,
      ),
      disk(host),
    ),
    element(
      "div",
      { class: "host-foot" },
      history,
      version && element("span", {}, `Qubefabric version ${version}`),
    ),
  );
}
