//! The pages. They are part of this program, so nobody can exchange them alone.

use crate::http::Response;

const SCRIPT: &str = "text/javascript; charset=utf-8";

/// Includes files from `clients/web`.
macro_rules! files {
    ($($path:literal, $kind:expr, $file:literal;)*) => {
        &[$(($path, $kind, include_bytes!(concat!("../../../clients/web/", $file)))),*]
    };
}

/// Address, kind and content.
const FILES: &[(&str, &str, &[u8])] = files! {
    "/", "text/html; charset=utf-8", "public/index.html";
    "/external", "text/html; charset=utf-8", "public/index.html";
    "/style.css", "text/css; charset=utf-8", "public/style.css";
    "/navigation.css", "text/css; charset=utf-8", "public/navigation.css";
    "/menus.css", "text/css; charset=utf-8", "public/menus.css";
    "/host.css", "text/css; charset=utf-8", "public/host.css";
    "/overview.css", "text/css; charset=utf-8", "public/overview.css";
    "/icon.svg", "image/svg+xml", "public/icon.svg";
    "/brand.svg", "image/svg+xml", "public/brand.svg";
    "/account.js", SCRIPT, "dist/account.js";
    "/additions.js", SCRIPT, "dist/additions.js";
    "/address.js", SCRIPT, "dist/address.js";
    "/alerts.js", SCRIPT, "dist/alerts.js";
    "/assistant.js", SCRIPT, "dist/assistant.js";
    "/audit.js", SCRIPT, "dist/audit.js";
    "/backups.js", SCRIPT, "dist/backups.js";
    "/channel.js", SCRIPT, "dist/channel.js";
    "/chart.js", SCRIPT, "dist/chart.js";
    "/choice.js", SCRIPT, "dist/choice.js";
    "/commands.js", SCRIPT, "dist/commands.js";
    "/compose.js", SCRIPT, "dist/compose.js";
    "/connections.js", SCRIPT, "dist/connections.js";
    "/create.js", SCRIPT, "dist/create.js";
    "/cube.js", SCRIPT, "dist/cube.js";
    "/disks.js", SCRIPT, "dist/disks.js";
    "/docker.js", SCRIPT, "dist/docker.js";
    "/egress.js", SCRIPT, "dist/egress.js";
    "/enter.js", SCRIPT, "dist/enter.js";
    "/extension.js", SCRIPT, "dist/extension.js";
    "/external.js", SCRIPT, "dist/external.js";
    "/voucher.js", SCRIPT, "dist/voucher.js";
    "/format.js", SCRIPT, "dist/format.js";
    "/care.js", SCRIPT, "dist/care.js";
    "/yaml.js", SCRIPT, "dist/yaml.js";
    "/exports.js", SCRIPT, "dist/exports.js";
    "/software.js", SCRIPT, "dist/software.js";
    "/logs.js", SCRIPT, "dist/logs.js";
    "/manner.js", SCRIPT, "dist/manner.js";
    "/firewall.js", SCRIPT, "dist/firewall.js";
    "/host.js", SCRIPT, "dist/host.js";
    "/icons.js", SCRIPT, "dist/icons.js";
    "/images.js", SCRIPT, "dist/images.js";
    "/incident.js", SCRIPT, "dist/incident.js";
    "/ingress.js", SCRIPT, "dist/ingress.js";
    "/keyboard.js", SCRIPT, "dist/keyboard.js";
    "/kubernetes.js", SCRIPT, "dist/kubernetes.js";
    "/kms.js", SCRIPT, "dist/kms.js";
    "/line.js", SCRIPT, "dist/line.js";
    "/machine.js", SCRIPT, "dist/machine.js";
    "/main.js", SCRIPT, "dist/main.js";
    "/manifest.js", SCRIPT, "dist/manifest.js";
    "/menus.js", SCRIPT, "dist/menus.js";
    "/navigation.js", SCRIPT, "dist/navigation.js";
    "/orders.js", SCRIPT, "dist/orders.js";
    "/overview.js", SCRIPT, "dist/overview.js";
    "/page.js", SCRIPT, "dist/page.js";
    "/partitions.js", SCRIPT, "dist/partitions.js";
    "/pending.js", SCRIPT, "dist/pending.js";
    "/passkey.js", SCRIPT, "dist/passkey.js";
    "/renew.js", SCRIPT, "dist/renew.js";
    "/root.js", SCRIPT, "dist/root.js";
    "/rows.js", SCRIPT, "dist/rows.js";
    "/s3.js", SCRIPT, "dist/s3.js";
    "/screen.js", SCRIPT, "dist/screen.js";
    "/secrets.js", SCRIPT, "dist/secrets.js";
    "/server.js", SCRIPT, "dist/server.js";
    "/sheets.js", SCRIPT, "dist/sheets.js";
    "/sites.js", SCRIPT, "dist/sites.js";
    "/space.js", SCRIPT, "dist/space.js";
    "/storage.js", SCRIPT, "dist/storage.js";
    "/templates.js", SCRIPT, "dist/templates.js";
    "/updates.js", SCRIPT, "dist/updates.js";
    "/users.js", SCRIPT, "dist/users.js";
};

/// Finds a file by its address.
pub fn find(path: &str) -> Option<Response> {
    let (_, kind, body) = FILES.iter().find(|(known, ..)| *known == path)?;
    Some(Response {
        status: 200,
        kind,
        body: body.to_vec(),
    })
}
