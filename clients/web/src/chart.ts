// How much was used over time, as two charts with the same time below them.

import { moment, size } from "./format.js";
import { element, table, tell } from "./page.js";
import { data } from "./server.js";

/** When, processor in percent, memory in MiB: the average of a minute. */
type Point = [number, number, number];

const WIDTH = 600;
const HEIGHT = 140;
/** Without any value for so long there is a gap. In seconds. */
const GAP = 180;
const HOURS = [1, 6, 24];

/** Points older than this are read again. In milliseconds. */
const FRESH = 30_000;

/** Chosen for all charts until the page is left. */
let hours = 1;
/** What was read last, so that a renewed page does not begin empty. */
let known: { cube: string | null; points: Point[]; at: number } | undefined;

function shape<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attributes: Record<string, string | number>,
): SVGElementTagNameMap[K] {
  const made = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [name, value] of Object.entries(attributes)) made.setAttribute(name, String(value));
  return made;
}

/** The next round number, so that the top of the chart can be read. */
function above(value: number): number {
  const step = 10 ** Math.floor(Math.log10(Math.max(value, 1)));
  return [1, 2, 5, 10].map((times) => times * step).find((top) => top >= value) ?? value;
}

function chart(
  title: string,
  points: [number, number][],
  [from, to]: [number, number],
  top: number,
  show: (value: number) => string,
  compact: boolean,
): HTMLElement {
  if (compact && !points.length) return element("div", { class: "no-history" }, "No history");
  const x = (time: number) => ((time - from) / (to - from)) * WIDTH;
  const y = (value: number) => HEIGHT - (Math.min(value, top) / top) * HEIGHT;
  const drawing = shape("svg", {
    viewBox: `0 0 ${WIDTH} ${HEIGHT}`,
    preserveAspectRatio: "none",
    role: "img",
    tabindex: 0,
  });
  const latest = points.at(-1);
  const most = Math.max(0, ...points.map(([, value]) => value));
  const words = latest ? `now ${show(latest[1])}, at most ${show(most)}` : "nothing measured yet";
  drawing.setAttribute("aria-label", `${title}: ${words}`);
  const fill = `host-${title.toLowerCase()}`;
  if (compact) {
    const gradient = shape("linearGradient", { id: fill, x1: 0, x2: 0, y1: 0, y2: 1 });
    gradient.append(
      shape("stop", { offset: 0, "stop-color": "currentColor", "stop-opacity": 0.25 }),
      shape("stop", { offset: 1, "stop-color": "currentColor", "stop-opacity": 0.02 }),
    );
    drawing.append(gradient);
  } else {
    for (const part of [0, 0.5, 1]) {
      const height = part * HEIGHT;
      drawing.append(shape("line", { class: "grid", x1: 0, x2: WIDTH, y1: height, y2: height }));
    }
  }
  const runs: [number, number][][] = [];
  for (const point of points) {
    const run = runs.at(-1);
    const before = run?.at(-1);
    if (run && before && point[0] - before[0] <= GAP) run.push(point);
    else runs.push([point]);
  }
  for (const run of runs) {
    const [first, last] = [run[0], run.at(-1)];
    if (!first || !last) continue;
    const path = run.map(([time, value]) => `${x(time).toFixed(1)},${y(value).toFixed(1)}`).join(" L");
    // A single value would be invisible.
    const line = run.length === 1 ? `M${path} h1` : `M${path}`;
    const ground = `M${x(first[0])},${HEIGHT} L${path} L${x(last[0])},${HEIGHT} Z`;
    const area: Record<string, string> = compact
      ? { fill: `url(#${fill})`, d: ground }
      : { class: "ground", d: ground };
    drawing.append(shape("path", area), shape("path", { class: "course", d: line }));
  }
  const cross = shape("line", { class: "cross", y1: 0, y2: HEIGHT, visibility: "hidden" });
  drawing.append(cross);
  const reading = element("div", { class: "reading", hidden: true });
  let place = points.length - 1;
  const point = () => {
    const found = points[place];
    if (!found) return;
    const [time, value] = found;
    const at = x(time);
    for (const end of ["x1", "x2"]) cross.setAttribute(end, String(at));
    cross.setAttribute("visibility", "visible");
    reading.replaceChildren(element("strong", {}, show(value)), ` ${moment(time)}`);
    reading.hidden = false;
    if (compact) return;
    // It stays inside of the chart.
    reading.style.left = at < WIDTH / 2 ? `${(at / WIDTH) * 100}%` : "auto";
    reading.style.right = at < WIDTH / 2 ? "auto" : `${100 - (at / WIDTH) * 100}%`;
  };
  const leave = () => {
    cross.setAttribute("visibility", "hidden");
    reading.hidden = true;
  };
  drawing.addEventListener("pointermove", (event) => {
    const frame = drawing.getBoundingClientRect();
    const time = from + ((event.clientX - frame.left) / frame.width) * (to - from);
    const distance = (index: number) => Math.abs((points[index]?.[0] ?? 0) - time);
    place = points.reduce((best, _, index) => (distance(index) < distance(best) ? index : best), 0);
    point();
  });
  drawing.addEventListener("pointerleave", leave);
  drawing.addEventListener("focus", point);
  drawing.addEventListener("blur", leave);
  drawing.addEventListener("keydown", (event) => {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!step) return;
    event.preventDefault();
    place = Math.min(Math.max(place + step, 0), points.length - 1);
    point();
  });
  if (compact) return element("figure", {}, drawing, reading);
  const clock = (time: number) => moment(time).split(", ").at(-1)?.slice(0, 5) ?? "";
  return element(
    "figure",
    {},
    element("figcaption", {}, element("strong", {}, title), element("span", { class: "quiet" }, words)),
    drawing,
    reading,
    element(
      "div",
      { class: "scale hint" },
      element("span", {}, clock(from)),
      element("span", {}, `the top is ${show(top)}`),
      element("span", {}, clock(to)),
    ),
  );
}

/** The same as numbers, one row for every hour or ten minutes. */
function numbers(points: Point[]): HTMLElement {
  const step = hours === 1 ? 600 : 3600;
  const groups = new Map<number, Point[]>();
  for (const point of points) {
    const begin = Math.floor(point[0] / step) * step;
    groups.set(begin, [...(groups.get(begin) ?? []), point]);
  }
  const most = (group: Point[], index: 1 | 2) => Math.max(...group.map((point) => point[index]));
  const rows = [...groups].reverse().map(([begin, group]) => [
    moment(begin),
    `${most(group, 1)} %`,
    size(most(group, 2)),
  ]);
  return table(["From", "Processor at most", "Memory at most"], rows, "Nothing was measured.");
}

/** One history request supplies both charts and the table for the selected time range. */
export function usageCharts(cube: string | null, memoryLimit: number | undefined, compact = false) {
  const processor = element("div", { "data-unit": true });
  const memory = element("div", { "data-unit": true });
  const rows = element("div", { "data-unit": true });
  const history = element("details", {}, element("summary", {}, "As numbers"), rows);
  const before = known?.cube === cube ? known : undefined;
  // The page may be older than what was read last.
  const points = () => (known?.cube === cube ? known.points : []);
  const buttons = HOURS.map((count) => {
    const label = count === 1 ? "Last hour" : `Last ${count} hours`;
    const made = element(
      "button",
      { type: "button", class: "plain", "aria-label": label },
      compact ? `${count}h` : label,
    );
    made.addEventListener("click", () => {
      hours = count;
      draw();
    });
    return made;
  });
  const period = element(
    "div",
    { class: compact ? "host-period" : "buttons left", role: "group", "aria-label": "Usage history" },
    ...buttons,
  );
  const draw = () => {
    buttons.forEach((button, index) => button.setAttribute("aria-pressed", String(HOURS[index] === hours)));
    const to = Math.floor(Date.now() / 1000);
    const range: [number, number] = [to - hours * 3600, to];
    const shown = points().filter(([time]) => time >= range[0] && time <= to);
    const cpu = shown.map(([time, value]): [number, number] => [time, value]);
    const ram = shown.map(([time, , value]): [number, number] => [time, value]);
    const highest = Math.max(1, ...cpu.map(([, value]) => value));
    processor.replaceChildren(
      chart("Processor", cpu, range, cube ? above(highest) : 100, (value) => `${value} %`, compact),
    );
    const limit = memoryLimit || above(Math.max(1, ...ram.map(([, value]) => value)));
    memory.replaceChildren(chart("Memory", ram, range, limit, size, compact));
    rows.replaceChildren(numbers(shown));
  };
  draw();
  if (!before || Date.now() - before.at >= FRESH) {
    data<{ points: Point[] }>({ ask: "usage", cube })
      .then((answer) => {
        known = { cube, points: answer.points, at: Date.now() };
        draw();
      })
      .catch(tell);
  }
  return { period, processor, memory, history };
}

/** Full charts on the detail page of a Cube or gateway. */
export function course(cube: string | null, memoryLimit: number | undefined): HTMLElement {
  const { period, processor, memory, history } = usageCharts(cube, memoryLimit);
  return element("div", {}, period, element("div", { class: "charts" }, processor, memory), history);
}
