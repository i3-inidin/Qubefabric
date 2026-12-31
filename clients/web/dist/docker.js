// From the name of a Docker image, or a complete "docker run" line, to a running
// Cube: everything that the image says about itself is filled in.
import { formPage } from "./create.js";
import { short } from "./format.js";
import { read } from "./line.js";
import { give } from "./orders.js";
import { button, element, facts, field, notice, section } from "./page.js";
import { random } from "./secrets.js";
import { data } from "./server.js";
import { matching, steps, whole } from "./templates.js";
/** Until the page is loaded anew. Such a line can contain passwords. */
let line;
/** Made up once, so that the page can renew itself. */
const passwords = new Map();
/** The way to the image, which is the same as for a template. */
function way(image) {
    return {
        key: "docker",
        title: image,
        about: "",
        image,
        exact: true,
        name: "",
        manifest: () => ({}),
        notes: () => [],
    };
}
function overlap(one, other) {
    return `${one}/`.startsWith(`${other}/`) || `${other}/`.startsWith(`${one}/`);
}
/** Adds what somebody has written in the line. */
function merge(suggestion, wish, { server }) {
    const { manifest, password, notes } = suggestion;
    const environment = { ...manifest.environment };
    for (const [name, value] of Object.entries(wish.environment)) {
        // It is stored as a secret instead.
        if (password && name === password.variable)
            passwords.set(password.secret, value);
        else
            environment[name] = value;
    }
    const own = password && wish.environment[password.variable] !== undefined;
    if (own && !password.missing) {
        notes.push(`The secret ${password.secret} is there already. It counts, not the password in the line.`);
    }
    const open = Object.keys(environment).filter((one) => /(PASSWORD|SECRET|TOKEN)$/.test(one));
    if (open.length) {
        notes.push(`Whoever may look at this server can read variables. For ${open.join(", ")}, better store a secret.`);
    }
    const volumes = [...(manifest.volumes ?? [])];
    const writable = [...(manifest.writable ?? [])];
    const further = wish.folders.filter((path) => ![...volumes, ...writable].some((one) => overlap(one.path, path)));
    for (const path of further) {
        if (server.kms) {
            const name = volumes.length ? `data-${volumes.length + 1}` : "data";
            volumes.push({ name, path, sizeMib: 2048 });
        }
        else {
            writable.push({ path, sizeMib: 64 });
        }
    }
    const command = wish.entrypoint
        ? [wish.entrypoint, ...wish.words]
        : wish.words.length
            ? [...suggestion.entrypoint, ...wish.words]
            : undefined;
    const memoryMib = wish.memoryMib ?? manifest.memoryMib;
    const fits = (one) => ({
        ...one,
        sizeMib: Math.min(one.sizeMib, memoryMib),
    });
    return {
        ...suggestion,
        notes: [...notes, ...wish.notes],
        data: [...suggestion.data, ...further],
        manifest: {
            ...manifest,
            environment,
            volumes,
            writable: writable.map(fits),
            memoryMib,
            ...(command ? { command } : {}),
            ...(wish.user ? { user: wish.user } : {}),
        },
    };
}
/** Asks the server what it suggests for this image. */
async function suggest(image, overview) {
    const wish = line && whole(line.image) === image.name ? line : undefined;
    const ask = (name) => data({ ask: "suggest", image: image.image, name });
    const taken = (name) => overview.server.cubes.some((cube) => cube.name === name);
    const first = await ask(wish?.name ?? "");
    let name = first.name;
    for (let number = 2; taken(name); number += 1)
        name = `${first.name}-${number}`;
    const suggestion = name === first.name ? first : await ask(name);
    return wish ? merge(suggestion, wish, overview) : suggestion;
}
/** What will be started, for people. */
function shown({ name, manifest, command, ports, data: kept, password }) {
    const temporary = (manifest.writable ?? []).map((one) => one.path);
    const variables = Object.entries(manifest.environment ?? {});
    return facts([
        ["Name", name],
        ["Program", element("code", {}, (manifest.command ?? command).join(" "))],
        ["Runs as", manifest.user ?? "the user of the image"],
        ["Listens on", ports.join(", ") || "nothing that the image names"],
        ["Keeps data in", kept.join(", ")],
        ["Empty at each start", temporary.filter((path) => !kept.includes(path)).join(", ")],
        ["Password", password && `the secret ${password.secret}`],
        ["Variables", variables.map(([name, value]) => `${name}=${value}`).join("\n")],
        ["Limits", `${manifest.memoryMib} MiB memory, ${manifest.cpuPercent} percent of a core`],
    ]);
}
/** The third step: everything is there, one button starts it. */
function ready(suggestion, done) {
    const { name, manifest, folder, password, notes } = suggestion;
    let secret;
    if (password?.missing) {
        const made = passwords.get(password.secret) ?? random();
        passwords.set(password.secret, made);
        secret = field("Its password", { value: made, required: true }, `Note it down, it is never shown again. It is stored as the secret ${password.secret}`);
    }
    const start = async () => {
        if (secret && password) {
            if (!secret.input.reportValidity())
                return;
            const order = { order: "setSecret", name: password.secret, value: secret.input.value };
            if (!(await give(order, `Store ${password.secret}`)))
                return;
            // From now on it is there, even if the start fails.
            password.missing = false;
            passwords.delete(password.secret);
            secret.whole.remove();
            secret = undefined;
        }
        const words = JSON.stringify(manifest, null, 2);
        const order = { order: "startCube", cube: name, manifest: words, images: folder };
        if (await give(order, `Start ${name}`)) {
            line = undefined;
            done(name);
        }
    };
    return element("div", {}, shown(suggestion), ...notes.map((words) => notice(words.includes("LOST") ? "warn" : "", words)), secret ? element("div", { class: "fields" }, secret.whole) : null, element("div", { class: "buttons left" }, button("Start it", start), element("a", { href: `#adapt/${encodeURIComponent(manifest.image)}`, class: "button plain" }, "Change something first")), element("p", { class: "quiet" }, "Afterwards, publish its pages on the page Ingress, or let other Cubes reach it on the page Connections."));
}
/** The field in which everything begins. */
export function dockerSection(overview) {
    const input = field("Image or docker run line", { placeholder: "redis:8, or docker run -e POSTGRES_PASSWORD=… postgres:18", required: true }, "As on Docker Hub. Without a version, the latest one is meant");
    input.whole.classList.add("all");
    const begin = async () => {
        if (!input.input.reportValidity())
            return;
        const wish = read(input.input.value);
        const image = whole(wish.image);
        line = wish;
        if (!matching(way(image), overview)) {
            const order = { order: "fetchImage", name: image, account: "", secret: "", offline: false };
            if (!(await give(order, "Fetch an image")))
                return;
        }
        location.hash = `docker/${encodeURIComponent(image)}`;
    };
    const form = element("form", { class: "fields" }, input.whole);
    form.addEventListener("submit", (event) => event.preventDefault());
    form.append(element("div", { class: "all" }, button("Fetch and set up", begin)));
    return section("From Docker", element("p", { class: "quiet" }, "Qubefabric fetches the image, reads what it needs, and fills in user, folders, limits " +
        "and password. Then one button starts it."), form);
}
/** The page for one image. */
export async function dockerPage(image, overview, done, refresh) {
    const name = whole(image);
    const found = matching(way(name), overview);
    const suggestion = found?.accepted ? await suggest(found, overview) : undefined;
    const last = {
        title: "Start it with these settings",
        content: () => (suggestion ? ready(suggestion, done) : element("span", {})),
    };
    return [
        element("h1", {}, "From Docker"),
        section(name.replace(/@sha256:(.{12}).*/, ", $1"), steps(way(name), overview, refresh, last)),
    ];
}
/** The same settings as a form, to change them before the start. */
export async function adaptPage(digest, overview, done, refresh) {
    const image = overview.server.images.find((one) => one.image === digest && one.accepted);
    if (!image)
        return [notice("warn", `The image ${short(digest)} is not accepted here.`)];
    const { name, manifest, notes, password } = await suggest(image, overview);
    const missing = password?.missing
        ? [`Store its password first, below under Secrets, with the name ${password.secret}.`]
        : [];
    const chosen = {
        ...way(image.name),
        name,
        manifest: () => manifest,
        notes: () => [...missing, ...notes],
    };
    return formPage({ template: chosen, image: digest }, overview, done, refresh);
}
