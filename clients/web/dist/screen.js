// The screen of a virtual machine, with keyboard and mouse.
import { keyOf, LAYOUTS, tap, typed } from "./keyboard.js";
import { activate, roleHint } from "./orders.js";
import { button, choice, element, field, notice, tell } from "./page.js";
import { text, watch } from "./server.js";
/** So many milliseconds between two pictures, if nobody works. */
const CALM = 1000;
/** For so long after a key, somebody works. Then every change is shown at once. */
const WORKING = 60_000;
/** Pause after movements of the mouse, which come without end. */
const MOVING = 15;
/** So many keys and movements at a time, a little more to complete the last key. */
const TOGETHER = 40;
/** Keys count by their place, whatever is written on them. */
const BY_PLACE = "place";
const MODIFIERS = ["Shift", "Control", "Alt", "AltGraph", "Meta"];
/** There, the key Option writes further characters, as AltGr does elsewhere. */
const APPLE = /Mac|iPhone|iPad/.test(navigator.userAgent);
/** Brings a picture up to date. */
async function paint(canvas, { width, height, parts, data }) {
    const packed = Uint8Array.from(atob(data), (one) => one.charCodeAt(0));
    const stream = new Blob([packed]).stream().pipeThrough(new DecompressionStream("deflate"));
    const colors = new Uint8Array(await new Response(stream).arrayBuffer());
    if (canvas.width !== width)
        canvas.width = width;
    if (canvas.height !== height)
        canvas.height = height;
    const context = canvas.getContext("2d");
    let from = 0;
    for (const [left, top, width, height] of parts) {
        const picture = new ImageData(width, height);
        const pixels = picture.data;
        for (let to = 0; to < pixels.length; to += 4) {
            const isFirst = to % (width * 4) === 0;
            for (let color = 0; color < 3; color += 1) {
                const before = isFirst ? 0 : (pixels[to - 4 + color] ?? 0);
                pixels[to + color] = (before + (colors[from] ?? 0)) & 255;
                from += 1;
            }
            pixels[to + 3] = 255;
        }
        context?.putImageData(picture, left, top);
    }
}
/** Passes on what somebody does, in the right order. */
function sender(cube) {
    const waiting = [];
    let sending = false;
    const batch = () => {
        const acts = [];
        let pressed = 0;
        // A key that stays down between two messages would repeat itself in the machine.
        while (acts.length < TOGETHER || pressed > 0) {
            const next = waiting.shift();
            if (!next)
                break;
            if ("key" in next)
                pressed += next.down ? 1 : -1;
            acts.push(next);
        }
        return acts;
    };
    const flush = async () => {
        if (sending)
            return;
        sending = true;
        try {
            while (waiting.length > 0) {
                const acts = batch();
                await text({ ask: "press", cube, acts: JSON.stringify(acts) });
                if (acts.every((act) => "x" in act))
                    await new Promise((done) => setTimeout(done, MOVING));
            }
        }
        catch (error) {
            waiting.length = 0;
            tell(error);
        }
        finally {
            sending = false;
        }
    };
    return {
        /** Whether keys wait. Then a key that is held down need not repeat itself. */
        isBusy: () => waiting.length > 6,
        add(acts) {
            // Only the latest place of the pointer matters.
            const last = waiting.at(-1);
            if (last && "x" in last && acts[0] && "x" in acts[0])
                waiting.pop();
            waiting.push(...acts);
            void flush();
        },
    };
}
/** Keys that are held down during something else. */
function heldWith({ ctrlKey, altKey, metaKey }) {
    return [ctrlKey && "ctrl", altKey && "alt", metaKey && "meta_l"].filter((key) => key !== false);
}
/**
 * Where somebody types. The browser writes their characters into a hidden field, so
 * accents and every keyboard work. They go on to the machine as complete presses of keys:
 * however slow the way is, no key hangs or repeats itself.
 */
function keyboardOf(layout, act, isBusy) {
    const typing = element("textarea", {
        class: "typing", "aria-label": "Keyboard of the machine", rows: 1, spellcheck: "false",
        autocomplete: "off", autocapitalize: "off", autocorrect: "off",
    });
    const pass = () => {
        const words = typing.value;
        typing.value = "";
        try {
            if (words)
                act(typed(words, layout()));
        }
        catch (error) {
            tell(error);
        }
    };
    typing.addEventListener("input", (event) => {
        if (!event.isComposing)
            pass();
    });
    typing.addEventListener("compositionend", () => setTimeout(pass));
    // Alt and the Windows key open menus if nothing else is pressed meanwhile.
    let alone = "";
    typing.addEventListener("keydown", (event) => {
        const { key, code, shiftKey, altKey, ctrlKey } = event;
        if (event.isComposing)
            return;
        const byPlace = layout() === BY_PLACE;
        const writes = [...key].length === 1;
        const graph = event.getModifierState("AltGraph") || (APPLE && writes && altKey && !ctrlKey && !byPlace);
        alone = key === "Alt" || key === "Meta" ? code : "";
        if (alone)
            event.preventDefault();
        if (MODIFIERS.includes(key))
            return;
        // With AltGr, some systems say that Ctrl and Alt are pressed.
        const held = heldWith(event).filter((key) => !graph || key === "meta_l");
        if (!byPlace) {
            // The browser makes a character out of it.
            if (["Dead", "Process", "Unidentified", "Compose"].includes(key))
                return;
            if (writes && held.length === 0 && !(event.repeat && isBusy()))
                return;
            // What is written here has taken them into account.
            if (key === "CapsLock" || key === "NumLock")
                return;
        }
        event.preventDefault();
        if (event.repeat && isBusy())
            return;
        if (writes && !byPlace) {
            try {
                return act(typed(key, layout(), held));
            }
            catch {
                // For example with a Greek keyboard. Then the place has to do.
            }
        }
        const name = keyOf(code);
        if (shiftKey)
            held.unshift("shift");
        if (graph)
            held.unshift("alt_r");
        if (name)
            act(tap(name, held));
    });
    typing.addEventListener("keyup", ({ code }) => {
        const name = alone === code && keyOf(code);
        if (name)
            act(tap(name));
        alone = "";
    });
    typing.addEventListener("blur", () => void (alone = ""));
    return typing;
}
/** Passes on what the mouse does on the screen. */
function followMouse(canvas, act, focus) {
    const place = (event) => {
        const { left, top, width, height } = canvas.getBoundingClientRect();
        return { x: (event.clientX - left) / width, y: (event.clientY - top) / height };
    };
    let held = [];
    const click = (down) => (event) => {
        const name = ["left", "middle", "right"][event.button];
        if (!name)
            return;
        event.preventDefault();
        focus();
        if (down)
            held = [...(event.shiftKey ? ["shift"] : []), ...heldWith(event)];
        const keys = held.map((key) => ({ key, down }));
        const press = { button: name, down };
        act([place(event), ...(down ? [...keys, press] : [press, ...keys])]);
        if (!down)
            held = [];
    };
    canvas.addEventListener("mousedown", click(true));
    canvas.addEventListener("mouseup", click(false));
    // Somebody may let go of the button outside of the screen.
    canvas.addEventListener("pointerdown", (event) => canvas.setPointerCapture(event.pointerId));
    canvas.addEventListener("mousemove", (event) => act([place(event)]));
    canvas.addEventListener("contextmenu", (event) => event.preventDefault());
    canvas.addEventListener("wheel", (event) => {
        event.preventDefault();
        const name = event.deltaY < 0 ? "wheel-up" : "wheel-down";
        act([{ button: name, down: true }, { button: name, down: false }]);
    }, { passive: false });
}
/** The page. It renews its picture itself. */
export function screenPage(cube, overview, refresh) {
    const one = overview.server.cubes.find(({ name }) => name === cube);
    const back = element("a", { href: `#cube/${cube}` }, `Back to ${cube}`);
    if (!one?.machine)
        return [notice("warn", `There is no virtual machine ${cube}.`), back];
    if (one.state !== "running")
        return [notice("warn", `${cube} is not running.`), back];
    const canvas = element("canvas", { class: "screen", width: 1024, height: 768 });
    const state = element("p", { class: "quiet", role: "status" }, "Waiting for the first picture …");
    const say = (words) => {
        if (state.textContent !== words)
            state.textContent = words;
    };
    const may = overview.me.roles.some((role) => role.name === "commands" && role.minutesLeft !== null);
    let worked = Date.now();
    let wake = () => { };
    const rest = (time) => new Promise((done) => {
        wake = done;
        setTimeout(done, time);
    });
    const way = sender(cube);
    const act = (acts) => {
        worked = Date.now();
        wake();
        way.add(acts);
    };
    // This browser remembers it for each machine.
    const memory = `keyboard ${cube}`;
    const known = [localStorage.getItem(memory), one.machine.keyboard, "us"];
    const keyboard = choice("Keyboard of the machine", [
        ...Object.entries(LAYOUTS).map(([key, { name }]) => [key, name]),
        [BY_PLACE, "Another one: keys count by their place"],
    ], known.find((key) => key && (key === BY_PLACE || key in LAYOUTS)) ?? "us", "As it is set in the machine, usually English (US). Your own may be another one: your characters are translated");
    const typing = keyboardOf(() => keyboard.input.value, act, way.isBusy);
    const focus = () => typing.focus({ preventScroll: true });
    keyboard.input.addEventListener("change", () => {
        localStorage.setItem(memory, keyboard.input.value);
        focus();
    });
    if (may)
        followMouse(canvas, act, focus);
    let seen = "";
    const draw = async (wait) => {
        const changes = JSON.parse(await watch({ ask: "screen", cube, seen, wait }));
        await paint(canvas, changes);
        seen = changes.seen;
        say(may ? "Click on the screen to use the keyboard." : "You can look at it.");
    };
    const follow = async () => {
        await new Promise((done) => requestAnimationFrame(done));
        while (canvas.isConnected) {
            const works = Date.now() - worked < WORKING;
            let calm = document.hidden || !works;
            if (!document.hidden) {
                await draw(works).catch((error) => {
                    say(error instanceof Error ? error.message : String(error));
                    calm = true;
                });
            }
            if (calm)
                await rest(CALM);
        }
    };
    follow().catch(tell);
    const keys = (key, ...held) => () => {
        act(tap(key, held));
        focus();
    };
    const words = field("Type a text", {}, "For example a password or a long command");
    const type = () => {
        const layout = keyboard.input.value;
        act(typed(words.input.value, layout === BY_PLACE ? "us" : layout));
        words.input.value = "";
        focus();
    };
    return [
        element("div", { class: "title" }, element("h1", {}, `Screen of ${cube}`), back),
        may
            ? element("div", { class: "buttons left" }, button("Ctrl + Alt + Delete", keys("delete", "ctrl", "alt"), "plain"), button("Alt + Tab", keys("tab", "alt"), "plain"))
            : notice("", `You can only look. ${roleHint("commands")} `, button("Activate commands for 60 minutes", () => activate("commands").then(refresh))),
        element("div", { class: "display" }, may ? typing : null, canvas),
        state,
        may ? element("div", { class: "fields" }, keyboard.whole, words.whole) : "",
        may ? element("div", { class: "buttons left" }, button("Type it", type, "plain")) : "",
    ].filter((part) => part !== "");
}
