// The navigation and the pages share the same small set of symbols.
const PATHS = {
    menu: "M3 5h18M3 12h18M3 19h18",
    close: "m6 6 12 12M6 18 18 6",
    plus: "M12 5v14M5 12h14",
    Cubes: "m12 2 9 5v10l-9 5-9-5V7zM3 7l9 5 9-5m-9 5v10M7.5 4.5l9 5",
    Images: "m12 2 10 5-10 5L2 7zM2 12l10 5 10-5M2 17l10 5 10-5",
    Storage: "M4 6c0-5 16-5 16 0s-16 5-16 0v12c0 5 16 5 16 0V6M4 12c0 5 16 5 16 0",
    Backups: "M3 5v5h5M3 10a9 9 0 1 1 2.4 8.3M12 7v5l3 2",
    Connections: "M9 3h6v5H9zM3 16h6v5H3zM15 16h6v5h-6zM12 8v4M6 16v-4h12v4",
    Ingress: "M13 4h6a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-6M3 12h12m-5-5 5 5-5 5",
    Egress: "M10 4H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h5m-1-8h12m-5-5 5 5-5 5",
    Firewall: "M12 2 4 5v6c0 5 4 9 8 11 4-2 8-6 8-11V5zM8.8 11.6l2.2 2.2 4.5-4.5",
    Alerts: "M4 17h16l-2-4V9a6 6 0 1 0-12 0v4zM10 20a2 2 0 0 0 4 0M12 3V2",
    Updates: "M20 5v5h-5M4 19v-5h5M20 10a8.3 8.3 0 0 0-14-4M4 14a8.3 8.3 0 0 0 14 4",
    Logs: "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6M8 12h8M8 16h6",
    Assistant: "M10 4c.9 6.2 2.4 7.6 8 9-5.6 1.4-7.1 2.8-8 9-1.1-6.2-2.4-7.6-8-9 5.6-1.4 6.9-2.8 8-9zM19 2v6m-3-3h6",
    Users: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M13 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0M22 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8",
    server: "M4 3h16a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM4 14h16a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1zM7 6.5h.3M7 17.5h.3",
    cpu: "M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
    ram: "M2 6h20v12H2zM6 10v3m4-3v3m4-3v3m4-3v3M6 18v2m4-2v2m4-2v2m4-2v2",
    disk: "M2 14h20v5a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1zM2 14l3-9h14l3 9M6 17h.1m3 0h.1",
    right: "m9 6 6 6-6 6",
    up: "m6 15 6-6 6 6",
    arrow: "M4 12h16m-6-6 6 6-6 6",
    back: "M20 12H4m6-6-6 6 6 6",
    alert: "M10.3 4a2 2 0 0 1 3.4 0l8 14a2 2 0 0 1-1.7 3H4a2 2 0 0 1-1.7-3zM12 9v4m0 4h.01",
    terminal: "m4 5 7 7-7 7m9-1h7",
    vm: "M4 3h16a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM12 18v3m-4 0h8M6 7l3 3-3 3m6 0h4",
    world: "M2 12a10 10 0 1 1 20 0 10 10 0 1 1-20 0M2 12h20m-10-10c-6 4-6 16 0 20 6-4 6-16 0-20z",
    check: "m4 12 5 5 11-11",
};
const SVG = "http://www.w3.org/2000/svg";
/** The adjacent text or the control names the icon for screen readers. */
export function icon(name) {
    const drawing = document.createElementNS(SVG, "svg");
    drawing.setAttribute("class", "icon");
    drawing.setAttribute("width", "17");
    drawing.setAttribute("height", "17");
    drawing.setAttribute("aria-hidden", "true");
    const path = (d, fill = "none") => {
        const line = document.createElementNS(SVG, "path");
        line.setAttribute("d", d);
        line.setAttribute("fill", fill);
        drawing.append(line);
    };
    if (name === "cube") {
        drawing.setAttribute("viewBox", "0 0 20 20");
        path("M10 1 18 5.4 10 10 2 5.4z", "#54affd");
        path("m2 5.4 8 4.6v9l-8-4.6z", "#2c82e6");
        path("m18 5.4-8 4.6v9l8-4.6z", "#1658bd");
    }
    else {
        drawing.setAttribute("viewBox", "0 0 24 24");
        drawing.setAttribute("stroke", name === "vm" ? "light-dark(#7053c8, #b1a1ff)" : "currentColor");
        drawing.setAttribute("stroke-width", name === "alert" ? "2" : "1.75");
        drawing.setAttribute("stroke-linecap", "round");
        drawing.setAttribute("stroke-linejoin", "round");
        path(PATHS[name]);
    }
    return drawing;
}
