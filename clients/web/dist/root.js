// The folder in which backups and logs get their places.
import { size } from "./format.js";
import { give } from "./orders.js";
import { button, element, extra, facts, field, notice, table, tell } from "./page.js";
import { data } from "./server.js";
function show(storage, refresh) {
    const { folder, exists, usual, ownDisk, freeMib, totalMib, disks } = storage;
    const place = field("Full path of the folder", { required: true, placeholder: "/srv/disk/qubefabric-data" }, "It is created if it is missing. A network folder that the server has mounted is fine as well");
    const rows = disks.map((disk) => [
        element("code", {}, disk.at),
        `${size(disk.freeMib)} of ${size(disk.totalMib)} free`,
        disk.own ? "the disk of the server itself" : "",
        disk.folder === folder
            ? "in use"
            : button("Take it", () => {
                place.input.value = disk.folder;
                place.input.focus();
            }, "plain"),
    ]);
    const send = () => give({ order: "setStorage", folder: place.input.value.trim() }, "Folder for backups and logs").then(refresh);
    return [
        facts([
            ["Folder", element("code", {}, folder)],
            ["Room", freeMib !== null && totalMib !== null ? `${size(freeMib)} of ${size(totalMib)} free` : null],
            ["State", exists ? null : usual ? "It is created as soon as it is needed." : null],
        ]),
        ...(exists || usual
            ? []
            : [notice("bad", "This folder is not there. Is its disk connected?")]),
        ...(ownDisk
            ? [
                notice("warn", "This is the disk of the server itself. If it fails, backups on it are lost as well."),
            ]
            : []),
        extra("Choose another folder", "Use this folder", [element("div", { class: "all" }, table(["Disk", "Room", "", ""], rows, "")), place.whole], send),
    ];
}
/** Where somebody chooses this folder. */
export function rootNote() {
    return element("p", { class: "quiet" }, "The folder that contains both backups and logs is chosen on the page ", element("a", { href: "#storage/folder" }, "Storage"), ".");
}
/** Everything about the folder. The disks may be slow, so it comes a bit later. */
export function rootFolder(refresh) {
    const whole = element("div", {}, element("p", { class: "quiet" }, "Looking at the disks …"));
    data({ ask: "storage" })
        .then((storage) => whole.replaceChildren(...show(storage, refresh)))
        .catch(tell);
    return whole;
}
