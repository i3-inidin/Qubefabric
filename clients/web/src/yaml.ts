// Reads the part of YAML that people use for Compose and Kubernetes files. What it
// does not know it refuses, instead of guessing. Numbers stay as they are written:
// the version 1.10 is not 1.1.

export type Value = string | number | boolean | null | Value[] | { [name: string]: Value };

interface Line {
  /** Number of spaces before it. */
  depth: number;
  text: string;
  /** Where it is in the file, for messages. */
  number: number;
}

function fail(words: string, number: number): never {
  throw new Error(`Line ${number} of the file: ${words}.`);
}

/** Cuts a comment off, unless it is inside of quotation marks. */
function bare(text: string): string {
  let quote = "";
  for (let at = 0; at < text.length; at += 1) {
    const letter = text[at] ?? "";
    if (quote) {
      if (letter === "\\" && quote === '"') at += 1;
      else if (letter === quote) quote = "";
    } else if (/["']/.test(letter) && /^$|[\s,[{:]/.test(text[at - 1] ?? "")) quote = letter;
    else if (letter === "#" && /^$|\s/.test(text[at - 1] ?? "")) return text.slice(0, at).trimEnd();
  }
  return text.trimEnd();
}

/** A word without quotation marks. */
function plain(text: string): Value {
  return /^(null|~|)$/i.test(text) ? null : text;
}

/** Reads values on one line: words, `[…]` and `{…}`. */
class Inline {
  #at = 0;
  readonly text: string;
  readonly number: number;
  readonly names: Map<string, Value>;

  constructor(text: string, number: number, names: Map<string, Value>) {
    this.text = text;
    this.number = number;
    this.names = names;
  }

  whole(): Value {
    const value = this.#value("");
    this.#space();
    if (this.#at < this.text.length) fail(`"${this.text.slice(this.#at)}" is not expected`, this.number);
    return value;
  }

  #space(): void {
    while (/\s/.test(this.text[this.#at] ?? "")) this.#at += 1;
  }

  /** `ends` are the letters that end a word without quotation marks. */
  #value(ends: string): Value {
    this.#space();
    const letter = this.text[this.#at];
    if (letter === "[") return this.#list();
    if (letter === "{") return this.#map();
    if (letter === '"' || letter === "'") return this.#quoted(letter);
    const begin = this.#at;
    while (this.#at < this.text.length && !ends.includes(this.text[this.#at] ?? "")) this.#at += 1;
    const word = this.text.slice(begin, this.#at).trim();
    if (word.startsWith("*")) {
      const value = this.names.get(word.slice(1));
      return value === undefined ? fail(`${word} is not known`, this.number) : value;
    }
    if (/^[!&|>%@`]/.test(word)) fail(`"${word}" cannot be read here`, this.number);
    return plain(word);
  }

  #quoted(quote: string): string {
    let word = "";
    for (this.#at += 1; this.#at < this.text.length; this.#at += 1) {
      const letter = this.text[this.#at] ?? "";
      const next = this.text[this.#at + 1] ?? "";
      if (letter === quote && quote === "'" && next === "'") {
        word += "'";
        this.#at += 1;
      } else if (letter === quote) {
        this.#at += 1;
        return word;
      } else if (letter === "\\" && quote === '"') {
        word += { n: "\n", t: "\t", r: "\r", "0": "\0" }[next] ?? next;
        this.#at += 1;
      } else word += letter;
    }
    return fail("a quotation mark is not closed", this.number);
  }

  #list(): Value[] {
    const all: Value[] = [];
    this.#at += 1;
    for (;;) {
      this.#space();
      if (this.text[this.#at] === "]") break;
      all.push(this.#value(",]"));
      this.#next("]");
    }
    this.#at += 1;
    return all;
  }

  #map(): { [name: string]: Value } {
    const all: { [name: string]: Value } = {};
    this.#at += 1;
    for (;;) {
      this.#space();
      if (this.text[this.#at] === "}") break;
      const name = String(this.#value(":,}"));
      const has = this.text[this.#at] === ":";
      if (has) this.#at += 1;
      all[name] = has ? this.#value(",}") : null;
      this.#next("}");
    }
    this.#at += 1;
    return all;
  }

  /** Goes on to the next entry, or stays at the end. */
  #next(end: string): void {
    this.#space();
    const letter = this.text[this.#at];
    if (letter === ",") this.#at += 1;
    else if (letter !== end) fail(`${end} is missing`, this.number);
  }
}

/** The name before a colon, and what follows it. */
function pair(text: string): [string, string] | undefined {
  const quoted = text.match(/^("(?:[^"\\]|\\.)*"|'(?:[^']|'')*')\s*:(?:\s+(.*))?$/);
  if (quoted) return [(quoted[1] ?? "").slice(1, -1), quoted[2] ?? ""];
  if (/^["'[{]/.test(text)) return undefined;
  const found = text.match(/^(.*?)\s*:(?:\s+(.*))?$/);
  return found ? [found[1] ?? "", found[2] ?? ""] : undefined;
}

class Reader {
  #at = 0;
  readonly #names = new Map<string, Value>();
  readonly #lines: Line[];
  readonly source: string[];

  /** `first` is the number of the first of these lines in the file. */
  constructor(source: string[], first: number) {
    this.source = source;
    this.#lines = source.map((text, index) => {
      const words = bare(text);
      const depth = words.length - words.trimStart().length;
      return { depth, text: words.trim(), number: first + index };
    });
  }

  whole(): Value {
    const line = this.#peek();
    if (!line) return null;
    const value = this.#block(line.depth);
    const left = this.#peek();
    return left ? fail("it is not indented like the lines before", left.number) : value;
  }

  /** The next line that is not empty. */
  #peek(): Line | undefined {
    while (this.#lines[this.#at]?.text === "") this.#at += 1;
    const line = this.#lines[this.#at];
    if (line && /^\s*\t/.test(this.source[this.#at] ?? "")) {
      fail("please use spaces instead of tabs", line.number);
    }
    return line;
  }

  /** Everything with this indentation. */
  #block(depth: number): Value {
    const line = this.#peek();
    if (!line) return null;
    if (/^-(\s|$)/.test(line.text)) return this.#list(depth);
    if (pair(line.text)) return this.#map(depth);
    this.#at += 1;
    return new Inline(this.#joined(line, depth), line.number, this.#names).whole();
  }

  #list(depth: number): Value[] {
    const all: Value[] = [];
    for (let line = this.#peek(); line?.depth === depth && /^-(\s|$)/.test(line.text); line = this.#peek()) {
      const rest = line.text.slice(1).trimStart();
      if (rest && (pair(rest) || /^-\s/.test(rest))) {
        // The first entry of a map or list stands behind the dash.
        line.depth += line.text.length - rest.length;
        line.text = rest;
        all.push(this.#block(line.depth));
      } else all.push(this.#after(rest, line, depth));
    }
    return all;
  }

  #map(depth: number): { [name: string]: Value } {
    const all: { [name: string]: Value } = {};
    for (let line = this.#peek(); line?.depth === depth; line = this.#peek()) {
      const [name, rest] = pair(line.text) ?? fail("a name with a colon is expected", line.number);
      // A list may stand as far left as the name before it.
      const value = this.#after(rest, line, depth, true);
      if (name !== "<<") {
        all[name] = value;
        continue;
      }
      for (const one of [value].flat()) {
        if (one && typeof one === "object" && !Array.isArray(one)) {
          for (const [key, inner] of Object.entries(one)) all[key] ??= inner;
        }
      }
    }
    return all;
  }

  /** What stands behind a name or a dash, or below it. */
  #after(rest: string, line: Line, depth: number, flat = false): Value {
    this.#at += 1;
    const anchor = rest.match(/^&(\S+)\s*(.*)$/);
    const words = anchor ? (anchor[2] ?? "") : rest;
    const value = this.#content(words, line, depth, flat);
    if (anchor) this.#names.set(anchor[1] ?? "", value);
    return value;
  }

  #content(words: string, line: Line, depth: number, flat: boolean): Value {
    const text = words.match(/^([|>])([+-]?)(\d?)([+-]?)$/);
    if (text) return this.#text(text[1] === ">", `${text[2]}${text[4]}`, depth, Number(text[3]));
    if (words) return new Inline(this.#joined({ ...line, text: words }, depth), line.number, this.#names).whole();
    const next = this.#peek();
    if (!next) return null;
    const below = next.depth > depth || (flat && next.depth === depth && /^-(\s|$)/.test(next.text));
    return below ? this.#block(next.depth) : null;
  }

  /** A value that goes on in the next lines, for example a long list in brackets. */
  #joined(line: Line, depth: number): string {
    let text = line.text;
    const goes = () => {
      const next = this.#peek();
      return next && (next.depth > depth || /^[\]}]/.test(next.text)) ? next : undefined;
    };
    for (let next = goes(); next; next = goes()) {
      if (!/^["'[{]/.test(text) && pair(next.text)) fail("it is indented too far", next.number);
      text += ` ${next.text}`;
      this.#at += 1;
    }
    return text;
  }

  /** Several lines of text. */
  #text(folded: boolean, end: string, depth: number, more: number): string {
    const lines: string[] = [];
    let indent = more ? depth + more : 0;
    for (; this.#at < this.source.length; this.#at += 1) {
      const line = this.source[this.#at] ?? "";
      const own = line.length - line.trimStart().length;
      if (line.trim() === "") {
        lines.push(indent ? line.slice(indent) : "");
        continue;
      }
      if (!indent && own > depth) indent = own;
      if (!indent || own < indent) break;
      lines.push(line.slice(indent));
    }
    const body = folded
      ? lines.join("\n").replace(/([^\n])\n(?=[^\n\s])/g, "$1 ").replace(/\n\n/g, "\n")
      : lines.join("\n");
    if (end.includes("+")) return `${body}\n`;
    const short = body.replace(/\n+$/, "");
    return end.includes("-") || !short ? short : `${short}\n`;
  }
}

/** All documents of a file. JSON is understood as well. */
export function documents(text: string): Value[] {
  const lines = text.replace(/^\ufeff/, "").split(/\r?\n/);
  const all: Value[] = [];
  let begin = 0;
  const take = (end: number) => {
    const value = new Reader(lines.slice(begin, end), begin + 1).whole();
    if (value !== null) all.push(value);
  };
  if (/^\s*[{[]/.test(text)) return [JSON.parse(text)];
  lines.forEach((line, at) => {
    if (!/^(---|\.\.\.)(\s|$)/.test(line) && !line.startsWith("%")) return;
    take(at);
    begin = at + 1;
  });
  take(lines.length);
  return all;
}
