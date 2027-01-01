// Parts of the form for a Cube: its own files, how to see that it works, and when
// it runs.

import { area, element, field, section } from "./page.js";
import { fields, type Row, read, rows, show } from "./rows.js";

/** A file that comes from the manifest. */
export interface Given {
  path: string;
  content: string;
  /** The content is Base64, because it is no text. */
  base64?: boolean;
  executable?: boolean;
}

/** How to see that a Cube works. */
export interface Check {
  port?: number | null;
  path?: string | null;
  command?: string[] | null;
  everySeconds?: number;
  timeoutSeconds?: number;
  failures?: number;
  startSeconds?: number;
  restart?: boolean;
}

/** When a Cube runs, if not always. */
export interface Schedule {
  everyMinutes?: number | null;
  at?: string[];
  days?: string[];
  retries?: number;
}

const quiet = (words: string) => element("p", { class: "quiet" }, words);

/** A choice that decides which of the other fields are there. */
function kinds(label: string, names: Record<string, string>, parts: [string[], HTMLElement][]) {
  const options = Object.entries(names);
  const input = element(
    "select",
    {},
    ...options.map(([value, words]) => element("option", { value }, words)),
  );
  const choose = (kind: string) => {
    input.value = kind;
    for (const [wanted, part] of parts) {
      part.hidden = !wanted.includes(kind);
      // A field that nobody sees is not checked.
      for (const one of part.querySelectorAll("input, textarea")) {
        (one as HTMLInputElement).disabled = part.hidden;
      }
    }
  };
  input.addEventListener("change", () => choose(input.value));
  return {
    whole: element("label", {}, element("span", {}, label), input),
    choose,
    chosen: () => input.value,
  };
}

const number = (label: string, value: number, min: number, hint = "") =>
  field(label, { type: "number", value, min, required: true }, hint);

/** The health check. */
export function health(before?: Check | null) {
  const port = number("Port", before?.port ?? 8080, 1);
  const path = field("Page", { value: before?.path ?? "/", required: true }, "For example /health");
  const command = area("Check command", 2, "", "Program and arguments in the Cube, one per line");
  command.input.value = before?.command ? show(before.command) : "";
  const every = number("Look every … seconds", before?.everySeconds ?? 10, 1);
  const patience = number("Seconds for an answer", before?.timeoutSeconds ?? 5, 1);
  const failures = number("Failures in a row", before?.failures ?? 3, 1, "Then it does not work");
  const begin = number("Seconds to get ready", before?.startSeconds ?? 60, 1);
  const again = element("input", { type: "checkbox", checked: before?.restart ?? false });
  const details = element(
    "div",
    {},
    fields(every.whole, patience.whole, failures.whole, begin.whole),
    element("label", { class: "check" }, again, "End it when it does not work, so that it starts again"),
  );
  const names = {
    none: "only that its program runs",
    port: "a port accepts connections",
    page: "a page is there",
    command: "a command in the Cube succeeds",
  };
  const kind = kinds("It works if", names, [
    [["port", "page"], port.whole],
    [["page"], path.whole],
    [["command"], command.whole],
    [["port", "page", "command"], details],
  ]);
  kind.choose(before?.command ? "command" : before?.path ? "page" : before?.port ? "port" : "none");
  return {
    whole: section(
      "Health",
      quiet("An update counts as done only when the new version works. If it stops working, there is an alert."),
      fields(kind.whole, port.whole, path.whole, command.whole),
      details,
    ),
    value: (): Check | undefined => {
      const chosen = kind.chosen();
      if (chosen === "none") return undefined;
      return {
        ...(chosen === "command"
          ? { command: read(command.input.value) }
          : { port: port.input.valueAsNumber }),
        ...(chosen === "page" ? { path: path.input.value.trim() } : {}),
        everySeconds: every.input.valueAsNumber,
        timeoutSeconds: patience.input.valueAsNumber,
        failures: failures.input.valueAsNumber,
        startSeconds: begin.input.valueAsNumber,
        restart: again.checked,
      };
    },
  };
}

const DAYS = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/** When it runs: always, once, or at certain times. */
export function times(before?: Schedule | null, restart = true) {
  const every = number("Minutes", before?.everyMinutes ?? 60, 1, "Counted from midnight, at most 1440");
  const at = field(
    "Times of day",
    { value: before?.at?.join(", ") ?? "", placeholder: "03:00, 15:30", required: true },
    "By the clock of this server, with commas between them",
  );
  const boxes = DAYS.map((day) =>
    element("input", { type: "checkbox", value: day, checked: before?.days?.includes(day) ?? false }),
  );
  const days = element(
    "div",
    {},
    quiet("Only on these days. Without a choice, on all."),
    element(
      "div",
      { class: "fields" },
      ...boxes.map((box) => element("label", { class: "check" }, box, box.value)),
    ),
  );
  const retries = number("Repeat a failed run up to … times", before?.retries ?? 0, 0);
  const names = {
    always: "always, also after its end and after a restart of the server",
    once: "once after every start by a person",
    every: "every so many minutes",
    at: "at times of the day",
  };
  const kind = kinds("It runs", names, [
    [["every"], every.whole],
    [["at"], at.whole],
    [["every", "at"], retries.whole],
    [["every", "at"], days],
  ]);
  kind.choose(before ? (before.everyMinutes ? "every" : "at") : restart ? "always" : "once");
  return {
    whole: section(
      "When it runs",
      fields(kind.whole, every.whole, at.whole, retries.whole),
      days,
    ),
    value: (): { restart: boolean; schedule?: Schedule } => {
      const chosen = kind.chosen();
      if (chosen === "always" || chosen === "once") return { restart: chosen === "always" };
      const schedule = {
        ...(chosen === "every"
          ? { everyMinutes: every.input.valueAsNumber }
          : { at: at.input.value.split(",").map((time) => time.trim()).filter(Boolean) }),
        days: boxes.filter((box) => box.checked).map((box) => box.value),
        retries: retries.input.valueAsNumber,
      };
      return { restart: false, schedule };
    },
  };
}

/** Reads a file of the person. */
export async function load(file: File): Promise<Pick<Given, "content" | "base64">> {
  const data = new Uint8Array(await file.arrayBuffer());
  try {
    const content = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(data);
    if (!content.includes("\0")) return { content };
  } catch {
    // It is no text.
  }
  let letters = "";
  for (const byte of data) letters += String.fromCharCode(byte);
  return { content: btoa(letters), base64: true };
}

function file(before?: Given): Row<Given> {
  // A text field changes the ends of lines, so what nobody touches stays as it is.
  let kept: Pick<Given, "content" | "base64"> = { content: "", ...before };
  const path = field("File in the Cube", {
    value: before?.path ?? "",
    placeholder: "/etc/app/settings.conf",
    required: true,
  });
  const words = area("Content", 6);
  words.input.required = false;
  const show = () => {
    words.input.value = kept.base64 ? "" : kept.content;
    words.input.placeholder = kept.base64
      ? `${Math.floor((kept.content.length * 3) / 4)} bytes, no text. What you type here replaces them`
      : "";
  };
  words.input.addEventListener("input", () => {
    kept = { content: words.input.value };
  });
  words.input.addEventListener("change", () => {
    if (!kept.base64 && words.input.value !== kept.content.replace(/\r\n?/g, "\n")) {
      kept = { content: words.input.value };
    }
  });
  show();
  const upload = field("Take it from this computer", { type: "file" });
  upload.input.addEventListener("change", async () => {
    const chosen = upload.input.files?.[0];
    if (!chosen) return;
    kept = await load(chosen);
    show();
  });
  const program = element("input", { type: "checkbox", checked: before?.executable ?? false });
  return {
    whole: fields(
      path.whole,
      upload.whole,
      words.whole,
      element("label", { class: "check" }, program, "It is a program"),
    ),
    value: () => ({
      path: path.input.value.trim(),
      content: kept.content,
      ...(kept.base64 ? { base64: true } : {}),
      ...(program.checked ? { executable: true } : {}),
    }),
  };
}

/** Files that are there at every start. */
export function files(before: Given[] = []) {
  const all = rows("Add a file", before, file);
  return {
    whole: section(
      "Files",
      quiet(
        "For example its configuration. They replace files of the image and can be read by " +
          "everybody here, so passwords belong under Secrets. Together at most 1 MiB.",
      ),
      all.whole,
    ),
    values: all.values,
  };
}
