// A person uses the web interface. Called by tests/cube/web.sh with the address
// of an invitation, the folder of an image, a folder for pictures, a certificate
// with its key, without the end of their names, a folder that does not exist yet, and
// the folder of an identity service and a language model.
import { request } from "node:https";
import { join } from "node:path";
import { assistant } from "./assistant.mjs";
import { Page, eventually } from "./browser.mjs";
import { create } from "./create.mjs";
import { network } from "./network.mjs";
import { outside } from "./outside.mjs";
import { everywhere, overview, smallScreen, stays } from "./overview.mjs";

const [invitation, images, pictures, proof, storage, service] = process.argv.slice(2);
const BUSYBOX =
  "mirror.gcr.io/library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213";
const page = await Page.start();
let failed = 0;

/** The page that a visitor of this website gets. */
const visitor = (name) =>
  new Promise((done, fail) => {
    const options = { host: "127.0.0.1", port: 443, servername: name, headers: { host: name }, rejectUnauthorized: false };
    const call = request(options, (answer) => {
      let text = "";
      answer.on("data", (part) => (text += part)).on("end", () => done(text));
    });
    call.on("error", fail).end();
  });

/** What follows needs what went wrong. Waiting for all of it takes too long. */
const ENOUGH = 3;

async function step(name, work) {
  if (failed >= ENOUGH) return;
  try {
    await work();
    console.log(`  ok    ${name}`);
  } catch (error) {
    failed += 1;
    console.log(`  FAIL  ${name}\n        ${error.message}`);
    const seen = await page.run(() => document.body.innerText).catch(() => "nothing");
    console.log(seen.replace(/^/gm, "        | "));
    await page.picture(join(pictures, `failed-${failed}.png`)).catch(() => {});
  }
}
const visit = (place) => page.run((hash) => void (location.hash = hash), place);
/** Leads from a template to its image, up to the third step. */
const fetched = async () => {
  await page.press("Fetch it");
  await confirm("Confirm", "is being fetched");
  await page.press("Look and accept", 180_000);
  await confirm("Confirm with passkey", "is accepted");
};
const confirm = async (button, answer) => {
  await page.press(button);
  await page.sees(answer, 60_000);
  await page.finish();
};

await step("an invitation names the account", async () => {
  await page.go(invitation);
  await page.sees("admin");
  await page.sees("laptop");
});
await step("a passkey is created", async () => {
  await page.press("Create passkey");
  await page.sees("Sign in with the passkey of this device.");
});
await step("the invitation cannot be used twice", async () => {
  await page.go("about:blank");
  await page.go(invitation);
  await page.sees("not valid any more");
  await page.press("To the sign-in page");
});
await step("the passkey signs in", async () => {
  await page.press("Sign in");
  await page.sees("New Cube");
});
await step("the session survives a reload", async () => {
  await page.call("Page.reload");
  await page.sees("New Cube");
});
await smallScreen({ page, step });
await step("an image is fetched", async () => {
  await visit("images");
  await page.sees("No image has been fetched yet.");
  await page.press("Fetch another image");
  await page.fill("Name of the image", BUSYBOX);
  await page.press("Fetch");
  await page.press("Activate operation for 60 minutes");
  await page.sees("nothing runs before somebody has accepted the image");
  await confirm("Confirm", "is being fetched");
  // The page looks again by itself.
  await page.sees("not accepted", 120_000);
  await page.picture(join(pictures, "images.png"));
});
await step("it is accepted with the passkey", async () => {
  await page.press("Look and accept");
  await page.press("Activate image-trust for 60 minutes");
  await page.sees("signed with the key of this server");
  await confirm("Confirm with passkey", "is accepted");
  await visit("images/keys");
  await page.sees("this server, for images that are accepted here");
  await visit("images");
});
await step("a Cube is described", async () => {
  await page.press("Use it");
  // Its settings are filled in from what the image says.
  await page.sees("New Cube: mirror.gcr.io/library/busybox");
  await page.fill("Name", "page");
  await page.fill("Command", JSON.stringify(["/bin/sh", "-c", 'echo "hello page, $GREETING, ${#PASSWORD} letters"; exec sleep 1000']));
  await page.fill("Seconds for an orderly stop", "2");
  await page.press("Look at the image");
  await page.sees("Origin");
});
await step("it gets a new secret", async () => {
  await page.press("Variables and files");
  await page.press("Store a new secret");
  await page.fill("Name of the secret", "password");
  await page.press("Make up a random one");
  await page.press("Store it");
  await confirm("Confirm", "the secret password is stored");
  await page.fill("As the variable", "PASSWORD");
  await page.press("Add a variable");
  await page.fill("Variable", "GREETING");
  await page.fill("Value", "good morning");
});
await step("everything is shown before the start", async () => {
  await page.picture(join(pictures, "create.png"));
  await page.press("Look at what will happen");
  await page.sees("cube page as page-1");
  await page.sees("password, as the file /run/secrets/password and as PASSWORD");
});
await step("the Cube starts", () => confirm("Confirm", "cube page is running as page-1"));
await step("its page shows state and output", async () => {
  await page.sees("running");
  await page.press("Output");
  await page.sees("hello page, good morning, 32 letters");
  await page.picture(join(pictures, "cube.png"));
});
await step("its output can be searched", async () => {
  await page.fill("Search", "NOWHERE");
  await page.sees("Nothing of what is kept contains this.");
  await page.fill("Search", "HELLO page");
  await page.sees("hello page, good morning, 32 letters");
});
await overview({ page, step, visit, pictures });
await step("its image is checked", async () => {
  await visit("images/checks");
  await page.press("Check now");
  await confirm("Confirm", "the images are being checked");
  await page.sees(", complete", 120_000);
  await visit("cube/page/versions");
  await page.sees("unknown: the image has no package list");
  await page.sees("its origin is no name that could lead to a newer one");
});
await step("somebody decides what happens by itself", async () => {
  await page.press("Decide what happens by itself");
  await page.fill("If it does something strange", "isolate");
  await page.press("Look at what will happen");
  await page.sees("the Cube is frozen without connections");
  await confirm("Confirm with passkey", "is as decided");
  await page.picture(join(pictures, "care.png"));
});
await step("a connection is allowed", async () => {
  await visit("connections");
  await page.fill("From", "page");
  await page.fill("To", "other");
  await page.fill("Port", "80");
  await page.press("Allow");
  await page.press("Activate connections for 60 minutes");
  await confirm("Confirm with passkey", "is allowed");
  await page.sees("→ other");
});
await step("it is withdrawn", async () => {
  await page.press("Withdraw");
  await confirm("Confirm", "no longer allowed");
  await page.sees("No connection is allowed.");
});
await network({ page, step, visit, confirm, pictures, proof });
await step("a new version is ordered", async () => {
  await visit("cube/page");
  await page.press("Change");
  // The same image, but from another program and signed by somebody else.
  await page.fill("Image", "another folder on the server");
  await page.fill("Image folder on the server", images);
  await page.fill("Memory in MiB", "128");
  await page.press("Look at what will happen");
  await page.sees("Nobody new is let in. Who is connected may finish.");
  await page.sees("128 MiB memory");
  await page.sees("password, as the file");
  // Its program does not react to the signal.
  await confirm("Confirm", "its time is up and it still runs");
  await page.press("Output");
  await page.sees("The latest 500 lines");
});
await step("the first page and the page for updates say so", async () => {
  await visit("");
  await page.sees("Cube page: the program of cube page was asked to stop");
  await visit("updates");
  await page.sees("A person can end it");
  await page.picture(join(pictures, "updates.png"));
});
await step("a person does not wait", async () => {
  await page.press("Do not wait");
  await page.press("Activate forced-end for 60 minutes");
  await confirm("Confirm with passkey", "page-2");
  await page.sees("No update is under way.");
});
await step("a maintenance window is set and removed", async () => {
  await visit("updates/maintenance");
  await page.press("Set");
  await confirm("Confirm", "22:00-04:00");
  await page.sees("Updates begin between 22:00-04:00");
  await page.press("Remove");
  await confirm("Confirm", "begin at");
  await page.sees("There is none, updates begin at once.");
});
await step("a forced end is confirmed with the passkey", async () => {
  await visit("cube/page");
  await page.sees("Return to the former version");
  await page.press("End by force");
  await confirm("Confirm with passkey", "has ended");
  await page.sees("ended");
});
await step("one button starts it again as it was", async () => {
  await page.press("Start");
  await page.sees("128 MiB memory");
  await confirm("Confirm", "is running as page-3");
  await page.press("End by force");
  await confirm("Confirm with passkey", "has ended");
  await page.sees("Delete");
});
await step("a folder for backups and logs is chosen", async () => {
  await visit("backups");
  await page.sees("No backups are made yet.");
  await visit("storage/folder");
  await page.sees("/srv/qubefabric-data");
  await page.press("Choose another folder");
  await page.fill("Full path of the folder", storage);
  await page.press("Use this folder");
  await page.sees("the folder is not there yet");
  await confirm("Confirm", "backups and logs get their places in");
  await visit("backups");
  await page.sees(`It is created in ${storage}`);
});
await step("everything is backed up", async () => {
  await page.fill("Name of the folder", "daily");
  await page.press("Look at what will happen");
  await page.sees("every day at 02:30");
  await confirm("Confirm", "a backup is made every day at 02:30");
  await page.press("Back up now");
  await confirm("Confirm", "a backup is being made");
  await page.sees("2 Cubes, 0 MiB in their volumes", 60_000);
  await visit("backups/restore");
  await page.sees("without secrets");
  await page.picture(join(pictures, "backups.png"));
  await visit("cube/page/storage");
});
await step("a Cube belongs into backups without its volumes", async () => {
  await page.fill("What belongs into them", "settings");
  await page.press("Save for backups");
  await confirm("Confirm", "cube page is backed up with its settings and its image");
});
await step("a Cube is taken elsewhere, and comes from there", async () => {
  await visit("backups/transfer");
  await page.press("Export a Cube");
  await page.fill("Cube", "page");
  await page.fill("Passphrase", "only used in these tests");
  await page.press("Look at the export");
  await page.press("Activate keys for 60 minutes");
  await confirm("Confirm with passkey", "cube page is being exported");
  await page.sees("cube page is in", 60_000);
  // The page before has the same form, and it would be replaced while it is filled in.
  await visit("");
  await page.sees("New Cube");
  await visit("backups/transfer");
  await page.press("Import a Cube");
  await page.fill("Name of the Cube here", "moved");
  await page.fill("Its passphrase", "only used in these tests");
  await page.press("Look at the import");
  await confirm("Confirm with passkey", "it is being brought back");
  await page.sees("moved is here", 60_000);
  await page.picture(join(pictures, "exports.png"));
  await visit("cube/moved");
  // The page before has such a button as well.
  await page.sees("has never been started");
  await page.press("Delete");
  await page.press("Activate data-deletion for 60 minutes");
  await confirm("Confirm with passkey", "cube moved was deleted");
  await visit("cube/page");
});
await step("newer versions of the software are looked for", async () => {
  await visit("updates/packages");
  await page.sees("Packages of the system");
  await visit("updates/daily");
  await page.press("Change what happens every day");
  await page.fill("Newer packages of the system", "Show them, and send an alert");
  await page.press("Look at the change");
  await page.sees("there is an alert, a person installs them");
  await confirm("Confirm", "are treated as decided");
  await page.press("Look for newer versions");
  await confirm("Confirm", "are being looked for");
  await page.sees("Latest: the search for newer versions, done on", 120_000);
  await page.picture(join(pictures, "software.png"));
  await visit("cube/page");
});
await step("the page of the firewall shows that it is off", async () => {
  await visit("firewall");
  await page.sees("It is off.");
  await page.press("Turn it on");
  await page.fill("Further ports", "5432@203.0.113.0/24");
  await page.press("Look at the firewall");
  await page.sees("Trial");
  await page.sees("5432@203.0.113.0/24");
  await page.picture(join(pictures, "firewall.png"));
  await page.finish("Cancel");
  await visit("cube/page");
});
await step("somebody is told when something is wrong", async () => {
  await visit("alerts/receivers");
  await page.sees("Nobody yet.");
  await page.fill("Mail server", "smtps://mail.example.org");
  await page.fill("Sender", "server@example.org");
  await page.fill("Receivers", "kim@example.org");
  await page.press("Look at what will happen");
  await confirm("Confirm", "problems are told to");
  await page.sees("none was needed yet");
  await visit("alerts/limits");
  await page.press("Choose the limits");
  await page.fill("Memory of a Cube in percent", "90");
  await page.press("Look at the limits");
  await page.sees("compared with what each may use: from 90 %");
  await confirm("Confirm", "count from these limits on");
  await page.picture(join(pictures, "alerts.png"));
  await visit("alerts/receivers");
  await page.press("Do not tell main any more");
  await confirm("Confirm", "is not told any more");
  await page.sees("Nobody yet.");
  await visit("cube/page");
});
await step("it is deleted", async () => {
  await page.press("Delete");
  await confirm("Confirm with passkey", "cube page was deleted");
  await page.sees("New Cube");
});
await step("it comes back from the backup", async () => {
  await visit("backups/restore");
  await page.press("Bring back");
  await page.sees("password stay as they are here now");
  await confirm("Confirm with passkey", "it is being brought back");
  await page.sees("page came back", 60_000);
  await visit("cube/page");
  await page.sees("has never been started");
  await page.press("Delete");
  await confirm("Confirm with passkey", "cube page was deleted");
  await page.sees("New Cube");
});
await step("then its secret is not needed any more", async () => {
  await visit("storage/secrets");
  await page.sees("no Cube");
  await page.press("Delete");
  await confirm("Confirm with passkey", "the secret password was deleted");
  await page.sees("There are no secrets.");
});
await step("disks are shown, and partitions ask for room first", async () => {
  await visit("storage/disks");
  await page.sees("/dev/");
  await visit("storage");
  await page.sees("There are no partitions.");
  await visit("storage/use");
  await page.sees("New volumes of Cubes");
});
await step("the form for the KMS follows the provider", async () => {
  await visit("storage/kms");
  await page.press("Connect");
  await page.fill("Who runs the KMS", "Azure Key Vault");
  await page.fill("Tenant", "tenant-1");
  await page.fill("Who runs the KMS", "AWS KMS");
  await page.fill("Region", "eu-central-1");
  await page.picture(join(pictures, "kms.png"));
  await page.fill("Who runs the KMS", "OVHcloud KMS");
  await page.fill("ID of the OKMS domain", "domain-1");
  await page.sees("An access policy has to let it");
  await page.picture(join(pictures, "kms-ovh.png"));
});
await step("ingress is set up in three steps", async () => {
  await visit("ingress");
  await page.sees("Set up ingress");
  await page.picture(join(pictures, "ingress-steps.png"));
  await fetched();
  await page.press("Start ingress");
  await confirm("Confirm", "cube ingress is running as ingress-1");
  await page.press("Visits");
  await page.sees("Visits and messages");
});
await create({ page, step, visit, confirm, fetched, visitor, pictures, proof, busybox: BUSYBOX });
await step("the gateway gets other limits", async () => {
  await visit("egress/gateway");
  await page.press("Change its limits");
  await page.fill("Memory in MiB", "2048");
  await page.press("Look at what will happen");
  await confirm("Confirm", "the gateway may use 2048 MiB memory");
  await page.sees("limit: 2048 MiB");
});
await step("it is replaced by a new one", async () => {
  const run = () => page.run(() => document.body.innerText.match(/internet-\d+/)?.[0]);
  const before = await eventually("the run of the gateway", run);
  await page.press("Restart");
  await confirm("Confirm with passkey", "another gateway has taken over");
  await eventually("another run", async () => ![before, undefined].includes(await run()));
  await page.picture(join(pictures, "egress.png"));
  await visit("");
  await page.sees("New Cube");
  const gateways = await page.run(() =>
    ["ingress", "egress"].every((name) => document.querySelector(`.gateways a[href="#${name}"]`)?.checkVisibility()),
  );
  if (!gateways) throw new Error("the ways in and out are missing");
  await page.press("Everything about this server");
  await page.sees("prototype, not released for operation");
  await page.picture(join(pictures, "overview-all.png"));
});
await step("the audit shows all of it", async () => {
  await visit("logs");
  await page.sees("entries, complete.");
  await page.press("Show more");
  await page.sees("force-end");
  await page.fill("Search", "trust-nobody");
  await page.sees("There is no such entry.");
  await page.fill("Search", "Accept-Image");
  await page.sees("accept-image");
  await page.picture(join(pictures, "audit.png"));
});
await step("every page and every page below it opens", () => everywhere({ page, visit }));
await step("a page stays while nothing changes", () => stays({ page, visit }));
await step("roles are decided anew, and one ends early", async () => {
  await visit("users");
  await page.press("Change roles");
  await page.press("Look at what will happen");
  await page.sees("holds exactly these roles already");
  await page.finish("Close");
  await visit("users/roles");
  await page.sees("Minutes");
  await page.sees("Held by");
  await page.press("End it");
  await page.picture(join(pictures, "account.png"));
});
await assistant({ page, step, visit, confirm, pictures, service });
await outside({ page, step, visit, confirm, pictures, service });
await step("the menu of the account leads to it", async () => {
  await visit("");
  await page.sees("New Cube");
  const open = () => page.run(() => document.querySelector(".profile").open);
  await page.click(".profile summary");
  if (!(await open())) throw new Error("the menu does not open");
  const found = await page.run(() => {
    const link = document.querySelector('.profile a[href="#account"]');
    link?.click();
    return Boolean(link);
  });
  if (!found) throw new Error("the account is missing in its menu");
  await page.sees("ends in");
  if (await open()) throw new Error("the menu stays open");
});
await step("signing out ends the session", async () => {
  await visit("account");
  await page.press("Sign out");
  await page.sees("Sign in with the passkey of this device.");
  await page.call("Page.reload");
  await page.sees("Sign in with the passkey of this device.");
});
await step("the passkey opens another one", async () => {
  await page.press("Sign in");
  await page.sees("Sign out");
  // This page looks again by itself.
  await visit("");
  await page.sees("New Cube");
});
console.log("signed in again");
await step("a removed passkey ends the session at once", async () => {
  await page.sees("Your session has ended.", 60_000);
  await page.press("Sign in");
  await page.sees("sign-in refused");
});
await step("the browser reported no problem", async () => {
  if (page.problems.length > 0) throw new Error(page.problems.join("\n"));
});
page.stop();
process.exitCode = failed ? 1 : 0;
