// What has to be pressed in a virtual machine so that it understands what somebody types
// here, whatever their own keyboard looks like.

/** Something that a person does. */
export type Act =
  | { key: string; down: boolean }
  | { button: string; down: boolean }
  | { x: number; y: number };

/** Names of keys at QEMU. Letters, digits and function keys follow a rule. */
const KEYS: Record<string, string> = {
  Enter: "ret", Space: "spc", Backspace: "backspace", Tab: "tab", Escape: "esc",
  ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
  ShiftLeft: "shift", ShiftRight: "shift_r", ControlLeft: "ctrl", ControlRight: "ctrl_r",
  AltLeft: "alt", AltRight: "alt_r", MetaLeft: "meta_l", MetaRight: "meta_r", ContextMenu: "menu",
  Minus: "minus", Equal: "equal", BracketLeft: "bracket_left", BracketRight: "bracket_right",
  Backslash: "backslash", IntlBackslash: "less", Semicolon: "semicolon", Quote: "apostrophe",
  Backquote: "grave_accent", Comma: "comma", Period: "dot", Slash: "slash", CapsLock: "caps_lock",
  Insert: "insert", Delete: "delete", Home: "home", End: "end", PageUp: "pgup", PageDown: "pgdn",
  PrintScreen: "print", ScrollLock: "scroll_lock", Pause: "pause", NumLock: "num_lock",
  NumpadEnter: "kp_enter", NumpadAdd: "kp_add", NumpadSubtract: "kp_subtract",
  NumpadMultiply: "kp_multiply", NumpadDivide: "kp_divide", NumpadDecimal: "kp_decimal",
};

/** The key at this place of a keyboard. What it means is up to the machine. */
export function keyOf(code: string): string | undefined {
  const simple = code.match(/^(?:Key|Digit)(.)$/)?.[1];
  if (simple) return simple.toLowerCase();
  const pad = code.match(/^Numpad(\d)$/)?.[1];
  if (pad) return `kp_${pad}`;
  return /^F\d{1,2}$/.test(code) ? code.toLowerCase() : KEYS[code];
}

/** The keys with characters, line by line. */
const PLACES = [
  "grave_accent 1 2 3 4 5 6 7 8 9 0 minus equal",
  "q w e r t y u i o p bracket_left bracket_right",
  "a s d f g h j k l semicolon apostrophe backslash",
  "less z x c v b n m comma dot slash",
].flatMap((line) => line.split(" "));

/** Keys that wait for a letter: what they write before a space, and their accent. */
const WAITING: Record<string, [string, string]> = {
  "ˋ": ["`", "\u0300"], "´": ["´", "\u0301"], "ˆ": ["^", "\u0302"],
  "˜": ["~", "\u0303"], "¨": ["¨", "\u0308"],
};

interface Layout {
  name: string;
  /** What the keys write alone, with Shift, with AltGr, and with both. */
  lines: string[][];
}

const NOTHING = ["             ", "            ", "            ", "           "];
const AMERICAN = {
  alone: ["`1234567890-=", "qwertyuiop[]", "asdfghjkl;'\\", " zxcvbnm,./"],
  shift: ["~!@#$%^&*()_+", "QWERTYUIOP{}", 'ASDFGHJKL:"|', " ZXCVBNM<>?"],
};

/** Keyboards by the names that Linux uses. */
export const LAYOUTS: Record<string, Layout> = {
  us: { name: "English (US)", lines: [AMERICAN.alone, AMERICAN.shift, NOTHING] },
  gb: {
    name: "English (UK)",
    lines: [
      ["`1234567890-=", "qwertyuiop[]", "asdfghjkl;'#", "\\zxcvbnm,./"],
      ['¬!"£$%^&*()_+', "QWERTYUIOP{}", "ASDFGHJKL:@~", "|ZXCVBNM<>?"],
      ["    €        ", "            ", "            ", "           "],
    ],
  },
  de: {
    name: "German",
    lines: [
      ["ˆ1234567890ß´", "qwertzuiopü+", "asdfghjklöä#", "<yxcvbnm,.-"],
      ['°!"§$%&/()=?ˋ', "QWERTZUIOPÜ*", "ASDFGHJKLÖÄ'", ">YXCVBNM;:_"],
      ["  ²³   {[]}\\ ", "@ €        ~", "            ", "|      µ   "],
    ],
  },
  ch: {
    name: "Swiss German",
    lines: [
      ["§1234567890'ˆ", "qwertzuiopü¨", "asdfghjklöä$", "<yxcvbnm,.-"],
      ['°+"*ç%&/()=?ˋ', "QWERTZUIOPè!", "ASDFGHJKLéà£", ">YXCVBNM;:_"],
      ["  @#   |¢  ´˜", "  €       []", "          {}", "\\          "],
    ],
  },
  fr: {
    name: "French",
    lines: [
      ["²&é\"'(-è_çà)=", "azertyuiopˆ$", "qsdfghjklmù*", "<wxcvbn,;:!"],
      [" 1234567890°+", "AZERTYUIOP¨£", "QSDFGHJKLM%µ", ">WXCVBN?./§"],
      ["  ~#{[|`\\^@]}", "  €        ¤", "            ", "           "],
    ],
  },
  es: {
    name: "Spanish",
    lines: [
      ["º1234567890'¡", "qwertyuiopˋ+", "asdfghjklñ´ç", "<zxcvbnm,.-"],
      ['ª!"·$%&/()=?¿', "QWERTYUIOPˆ*", "ASDFGHJKLÑ¨Ç", ">ZXCVBNM;:_"],
      ["\\|@#~ ¬      ", "  €       []", "          {}", "           "],
    ],
  },
  it: {
    name: "Italian",
    lines: [
      ["\\1234567890'ì", "qwertyuiopè+", "asdfghjklòàù", "<zxcvbnm,.-"],
      ['|!"£$%&/()=?^', "QWERTYUIOPé*", "ASDFGHJKLç°§", ">ZXCVBNM;:_"],
      ["           `~", "  €       []", "         @# ", "           "],
      ["             ", "          {}", "            ", "           "],
    ],
  },
  pl: {
    name: "Polish",
    lines: [
      AMERICAN.alone,
      AMERICAN.shift,
      ["             ", "  ę   € ó   ", "ąś      ł   ", " żźć  ń    "],
    ],
  },
};

/** One press of a key, with others held down meanwhile. Nothing stays pressed. */
export function tap(key: string, held: string[] = []): Act[] {
  const all = [...held, key];
  return [
    ...all.map((key): Act => ({ key, down: true })),
    ...all.reverse().map((key): Act => ({ key, down: false })),
  ];
}

/** What is held down for each line of a layout. */
const LAYERS = [[], ["shift"], ["alt_r"], ["shift", "alt_r"]];

/** Looks for a key that writes this. */
function place(one: string, { lines }: Layout, held: string[]): Act[] | undefined {
  for (const [layer, line] of lines.entries()) {
    const key = one === " " ? undefined : PLACES[[...line.join("")].indexOf(one)];
    if (key) return tap(key, [...(LAYERS[layer] ?? []), ...held]);
  }
  const small = one.toLowerCase();
  const key = small === one ? undefined : PLACES[[...(lines[2] ?? []).join("")].indexOf(small)];
  return key ? tap(key, ["shift", "alt_r", ...held]) : undefined;
}

/** The keys for a character, if this keyboard has it. */
function write(one: string, layout: Layout, held: string[]): Act[] | undefined {
  const simple = { " ": "spc", "\n": "ret", "\t": "tab" }[one];
  if (simple) return tap(simple, held);
  const waiting = Object.entries(WAITING);
  // Such a key writes nothing alone.
  const found = WAITING[one] ? undefined : place(one, layout, held);
  if (found) return found;
  const alone = waiting.find(([, [written]]) => written === one)?.[0];
  const first = alone && place(alone, layout, held);
  if (first) return [...first, ...tap("spc")];
  const [letter = "", accent, more] = one.normalize("NFD");
  const key = more ? undefined : waiting.find(([, [, sign]]) => sign === accent)?.[0];
  const [before, after] = [key && place(key, layout, held), place(letter, layout, held)];
  return before && after ? [...before, ...after] : undefined;
}

/** The keys for a text on a keyboard like this. */
export function typed(words: string, keyboard: string, held: string[] = []): Act[] {
  const layout = LAYOUTS[keyboard] ?? LAYOUTS["us"];
  return [...words.normalize("NFC").replaceAll("\r\n", "\n")].flatMap((one) => {
    const acts = layout && write(one, layout, held);
    if (acts) return acts;
    throw new Error(`There is no key for ${one} on the keyboard "${layout?.name}". If the machine uses another one, choose it below its screen.`);
  });
}
