// Renews a page that somebody is looking at. What is the same stays where it
// is, so that nothing flickers and nobody loses what they are about to press.
/** Somebody may have changed these, and the new page does not know it. */
const THEIRS = ["open", "hidden", "disabled", "aria-selected"];
/** Parts that renew themselves. */
const OWN = "[data-own]";
/** Parts whose content is replaced as a whole, for example a chart. */
const UNIT = "[data-unit]";
/** Measured, or only said about something. */
const PASSING = ["usage", "seconds", "filledMib", "detail", "sent", "looked", "checked"];
/** They run down. Without a value, nothing runs. */
const LEFT = ["secondsLeft", "minutesLeft", "daysLeft"];
/**
 * Everything that the orders of a page can depend on. Measured values change all
 * the time, but nobody gives an order about them.
 */
export function substance({ me, server }) {
    const host = { ...server.host, seconds: 0, cpuPercent: 0, memoryMib: 0, diskFreeMib: 0 };
    const cubes = server.cubes.map((cube) => ({ ...cube, memoryMib: 0 }));
    return JSON.stringify({ me, server: { ...server, host, cubes } }, (name, value) => {
        return PASSING.includes(name) || (LEFT.includes(name) && value !== null) ? 0 : value;
    });
}
/** Whether both are built the same way, so that only texts and values can differ. */
function alike(old, made) {
    if (old === made)
        return true;
    if (old.nodeName !== made.nodeName)
        return false;
    if (old instanceof Element && old.matches(`${OWN}, ${UNIT}`))
        return true;
    return siblings([...old.childNodes], [...made.childNodes]);
}
function siblings(old, made) {
    return old.length === made.length && old.every((one, index) => alike(one, made[index]));
}
function patch(old, made) {
    if (old === made)
        return;
    if (!(old instanceof Element && made instanceof Element)) {
        if (old.nodeValue !== made.nodeValue)
            old.nodeValue = made.nodeValue;
        return;
    }
    if (old.matches(OWN) || old.isEqualNode(made))
        return;
    if (old.matches(UNIT)) {
        old.replaceChildren(...made.childNodes);
        return;
    }
    for (const { name } of [...old.attributes]) {
        if (!THEIRS.includes(name) && !made.hasAttribute(name))
            old.removeAttribute(name);
    }
    for (const { name, value } of [...made.attributes]) {
        if (!THEIRS.includes(name) && old.getAttribute(name) !== value)
            old.setAttribute(name, value);
    }
    const parts = [...made.childNodes];
    [...old.childNodes].forEach((one, index) => patch(one, parts[index]));
}
/** Puts the new values into the old parts. Returns false if they are built differently. */
export function renew(old, made) {
    if (!siblings(old, made))
        return false;
    old.forEach((one, index) => patch(one, made[index]));
    return true;
}
/** Pictures that are shown already are used again. Otherwise they would be fetched again. */
export function keepPictures(made) {
    for (const one of made.querySelectorAll("picture")) {
        const before = [...document.querySelectorAll("picture")].find((other) => other.isEqualNode(one));
        if (before)
            one.replaceWith(before);
    }
}
/** What a new page has entered by itself does not count as entered by somebody. */
export function untouched(parts) {
    for (const part of parts) {
        if (!(part instanceof Element) || part.isConnected)
            continue;
        for (const one of part.querySelectorAll("input:not([type=password]), textarea")) {
            if (one.type === "checkbox")
                one.defaultChecked = one.checked;
            else if (one.value !== one.defaultValue)
                one.defaultValue = one.value;
        }
    }
}
