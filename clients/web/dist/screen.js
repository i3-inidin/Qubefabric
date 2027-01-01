// The screen of a virtual machine, with keyboard and mouse.
import { button, element, field, notice, tell } from "./page.js";
import { text } from "./server.js";
/** So many milliseconds between two pictures, if somebody works and if not. */
const QUICK = 250;
const SLOW = 1000;
/** For so long after a key, somebody works. */
const WORKING = 5000;
/** Keys are sent together after so many milliseconds. */
const TOGETHER = 60;
const MINUTES = 60;
/** Names of keys at QEMU. Letters, digits and function keys follow a rule. */
const KEYS = {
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
/** The key at this place of the keyboard. What it means is up to the machine. */
export function keyOf(code) {
    const simple = code.match(/^(?:Key|Digit)(.)$/)?.[1];
    if (simple)
        return simple.toLowerCase();
    const pad = code.match(/^Numpad(\d)$/)?.[1];
    if (pad)
        return `kp_${pad}`;
    return /^F\d{1,2}$/.test(code) ? code.toLowerCase() : KEYS[code];
}
/** Where characters are on an American keyboard: without shift, and with it. */
const PLACES = [
    ["minus", "-", "_"], ["equal", "=", "+"], ["bracket_left", "[", "{"], ["bracket_right", "]", "}"],
    ["backslash", "\\", "|"], ["semicolon", ";", ":"], ["apostrophe", "'", '"'],
    ["grave_accent", "`", "~"], ["comma", ",", "<"], ["dot", ".", ">"], ["slash", "/", "?"],
    ["spc", " ", " "], ["ret", "\n", "\n"], ["tab", "\t", "\t"],
    ...[...")!@#$%^&*("].map((above, digit) => [String(digit), String(digit), above]),
];
/** The keys for a text, as if somebody typed it on an American keyboard. */
export function typed(words) {
    return [...words].flatMap((one) => {
        const letter = /^[a-z]$/i.test(one);
        const place = PLACES.find(([, plain, above]) => one === plain || one === above);
        const key = letter ? one.toLowerCase() : place?.[0];
        if (!key)
            throw new Error(`There is no key for ${one} on an American keyboard.`);
        const shift = letter ? one !== key : place?.[1] !== one;
        const press = [{ key, down: true }, { key, down: false }];
        return shift ? [{ key: "shift", down: true }, ...press, { key: "shift", down: false }] : press;
    });
}
/** The page. It renews its picture itself. */
export function screenPage(cube, overview, refresh) {
    const one = overview.server.cubes.find(({ name }) => name === cube);
    const back = element("a", { href: `#cube/${cube}` }, `Back to ${cube}`);
    if (!one?.machine)
        return [notice("warn", `There is no virtual machine ${cube}.`), back];
    if (one.state !== "running")
        return [notice("warn", `${cube} is not running.`), back];
    const canvas = element("canvas", { class: "screen", tabindex: 0, width: 1024, height: 768 });
    const state = element("p", { class: "quiet", role: "status" }, "Waiting for the first picture …");
    const may = overview.me.roles.some((role) => role.name === "commands" && role.minutesLeft !== null);
    let worked = 0;
    let waiting = [];
    let sending = false;
    const flush = async () => {
        if (sending)
            return;
        sending = true;
        try {
            while (waiting.length > 0) {
                const acts = JSON.stringify(waiting.splice(0, 200));
                await text({ ask: "press", cube, acts });
            }
        }
        catch (error) {
            waiting = [];
            tell(error);
        }
        finally {
            sending = false;
        }
    };
    const act = (...acts) => {
        if (!may)
            return;
        worked = Date.now();
        // Only the latest place of the pointer matters.
        const last = waiting.at(-1);
        if (last && "x" in last && acts[0] && "x" in acts[0])
            waiting.pop();
        waiting.push(...acts);
        setTimeout(() => void flush(), TOGETHER);
    };
    const key = (down) => (event) => {
        const { code, repeat } = event;
        const key = keyOf(code);
        event.preventDefault();
        if (key && !(repeat && !down))
            act({ key, down });
    };
    const place = (event) => {
        const { left, top, width, height } = canvas.getBoundingClientRect();
        return { x: (event.clientX - left) / width, y: (event.clientY - top) / height };
    };
    const click = (down) => (event) => {
        const mouse = event;
        const name = ["left", "middle", "right"][mouse.button];
        if (!name)
            return;
        event.preventDefault();
        canvas.focus();
        act(place(mouse), { button: name, down });
    };
    canvas.addEventListener("keydown", key(true));
    canvas.addEventListener("keyup", key(false));
    canvas.addEventListener("mousedown", click(true));
    canvas.addEventListener("mouseup", click(false));
    canvas.addEventListener("mousemove", (event) => act(place(event)));
    canvas.addEventListener("contextmenu", (event) => event.preventDefault());
    canvas.addEventListener("wheel", (event) => {
        event.preventDefault();
        const name = event.deltaY < 0 ? "wheel-up" : "wheel-down";
        act({ button: name, down: true }, { button: name, down: false });
    }, { passive: false });
    const draw = async () => {
        const data = Uint8Array.from(atob(await text({ ask: "screen", cube })), (one) => one.charCodeAt(0));
        const picture = await createImageBitmap(new Blob([data], { type: "image/png" }));
        if (canvas.width !== picture.width)
            canvas.width = picture.width;
        if (canvas.height !== picture.height)
            canvas.height = picture.height;
        canvas.getContext("2d")?.drawImage(picture, 0, 0);
        state.textContent = may
            ? "Click on the screen to use the keyboard. Keys count by their place, so choose your keyboard in the machine."
            : "You can look at it.";
    };
    const follow = async () => {
        await new Promise((done) => requestAnimationFrame(done));
        while (canvas.isConnected) {
            if (!document.hidden) {
                await draw().catch((error) => {
                    state.textContent = error instanceof Error ? error.message : String(error);
                });
            }
            const pause = Date.now() - worked < WORKING ? QUICK : SLOW;
            await new Promise((done) => setTimeout(done, pause));
        }
    };
    follow().catch(tell);
    const keys = (...names) => () => {
        const down = names.map((key) => ({ key, down: true }));
        act(...down, ...[...names].reverse().map((key) => ({ key, down: false })));
        canvas.focus();
    };
    const words = field("Type a text", {}, "For example a password. As on an American keyboard");
    const type = () => {
        act(...typed(words.input.value));
        words.input.value = "";
        canvas.focus();
    };
    const activate = () => text({ ask: "activate", role: "commands", minutes: MINUTES }).then(refresh);
    return [
        element("div", { class: "title" }, element("h1", {}, `Screen of ${cube}`), back),
        may
            ? element("div", { class: "buttons left" }, button("Ctrl + Alt + Delete", keys("ctrl", "alt", "delete"), "plain"), button("Alt + Tab", keys("alt", "tab"), "plain"))
            : notice("", "To use its keyboard and mouse, you need the role commands. ", button(`Activate commands for ${MINUTES} minutes`, activate)),
        canvas,
        state,
        may ? element("div", { class: "fields" }, words.whole) : "",
        may ? element("div", { class: "buttons left" }, button("Type it", type, "plain")) : "",
    ].filter((part) => part !== "");
}
