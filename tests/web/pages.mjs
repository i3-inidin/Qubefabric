// A person uses the web interface. Called by tests/cube/web.sh with the address
// of an invitation, the folder of an image, a folder for pictures, a certificate
// with its key, without the end of their names, and a folder that does not exist yet.
import { request } from "node:https";
import { join } from "node:path";
import { Page, eventually } from "./browser.mjs";

const [invitation, images, pictures, proof, storage] = process.argv.slice(2);
const BUSYBOX =
  "mirror.gcr.io/library/busybox@sha256:3c6ae8008e2c2eedd141725c30b20d9c36b026eb796688f88205845ef17aa213";
const REDIS = "mirror.gcr.io/library/redis@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2";
const POSTGRES =
  "mirror.gcr.io/library/postgres@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5";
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
  await page.press("Done");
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
await step("an image is fetched", async () => {
  await visit("images");
  await page.sees("No image has been fetched yet.");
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
  await page.sees("this server, for images that are accepted here");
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
  await page.sees("hello page, good morning, 32 letters");
  await page.picture(join(pictures, "cube.png"));
});
await step("its output can be searched", async () => {
  await page.fill("Search", "NOWHERE");
  await page.sees("Nothing of what is kept contains this.");
  await page.fill("Search", "HELLO page");
  await page.sees("hello page, good morning, 32 letters");
});
await step("what it uses is measured", async () => {
  await visit("");
  await page.sees("Qubefabric version");
  await page.sees("free");
  // The first average is there after a minute.
  await page.sees("of 512 MiB");
  await page.picture(join(pictures, "overview.png"));
  await visit("cube/page");
  await page.sees("Last 24 hours");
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
await step("a way to the internet is allowed", async () => {
  await visit("egress");
  await page.sees("Every Cube is cut off from the internet.");
  await page.fill("Cube", "page");
  await page.fill("Target", "example.org:443");
  await page.press("Allow");
  await page.press("Activate internet for 60 minutes");
  await confirm("Confirm with passkey", "example.org:443");
  await page.sees("Withdraw");
});
await step("a port is opened", async () => {
  await visit("ingress");
  await page.fill("Port of this server", "8081");
  await page.fill("Leads to the Cube", "page");
  await page.fill("Port of the Cube", "8080");
  await page.press("Open");
  await confirm("Confirm with passkey", "8081");
  await page.sees("→ page:8080");
});
await step("a website is published", async () => {
  await page.fill("Name", "www.example.org");
  await page.fill("Cube with the pages", "page");
  await page.fill("Its port", "8080");
  await page.tick("I have a certificate of my own");
  await page.attach("Certificate", `${proof}.pem`);
  await page.attach("Its private key", `${proof}.key`);
  await page.press("Publish");
  await confirm("Confirm with passkey", "www.example.org");
  await page.sees("certificate valid for");
  await page.sees("The Cube ingress is not running.");
  await page.picture(join(pictures, "internet.png"));
});
await step("all of it is taken back", async () => {
  await page.press("Remove");
  await confirm("Confirm", "no longer published");
  await page.press("Close");
  await confirm("Confirm", "is closed");
  await visit("egress");
  await page.press("Withdraw");
  await confirm("Confirm", "no longer");
  await page.sees("Every Cube is cut off from the internet.");
});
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
  // The page of the Cube follows by itself. Going on before that would be undone.
  await page.sees("Output");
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
  await page.sees("/srv/qubefabric-data");
  await page.press("Choose another folder");
  await page.fill("Full path of the folder", storage);
  await page.press("Use this folder");
  await page.sees("the folder is not there yet");
  await confirm("Confirm", "backups and logs get their places in");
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
  await page.sees("without secrets");
  await page.picture(join(pictures, "backups.png"));
  await visit("cube/page");
});
await step("somebody is told when something is wrong", async () => {
  await visit("alerts");
  await page.sees("Nobody yet.");
  await page.fill("Mail server", "smtps://mail.example.org");
  await page.fill("Sender", "server@example.org");
  await page.fill("Receivers", "kim@example.org");
  await page.press("Look at what will happen");
  await confirm("Confirm", "problems are told to");
  await page.sees("none was needed yet");
  await page.picture(join(pictures, "alerts.png"));
  await page.press("No more alerts");
  await confirm("Confirm", "nobody outside is told any more");
  await visit("cube/page");
});
await step("it is deleted", async () => {
  await page.press("Delete");
  await page.press("Activate data-deletion for 60 minutes");
  await confirm("Confirm with passkey", "cube page was deleted");
  await page.sees("New Cube");
});
await step("it comes back from the backup", async () => {
  await visit("backups");
  await page.press("Bring back");
  await page.sees("password stay as they are here now");
  await confirm("Confirm with passkey", "it is being brought back");
  await page.sees("page came back", 60_000);
  await visit("cube/page");
  await page.press("Delete");
  await confirm("Confirm with passkey", "cube page was deleted");
  await page.sees("New Cube");
});
await step("then its secret is not needed any more", async () => {
  await visit("storage");
  await page.sees("no Cube");
  await page.press("Delete");
  await confirm("Confirm with passkey", "the secret password was deleted");
  await page.sees("There are no secrets.");
});
await step("ingress is set up in three steps", async () => {
  await visit("ingress");
  await page.sees("Set up ingress");
  await page.picture(join(pictures, "ingress-steps.png"));
  await fetched();
  await page.press("Start ingress");
  await confirm("Confirm", "cube ingress is running as ingress-1");
  await page.sees("Visits and messages");
});
await step("a web server comes from a template", async () => {
  await visit("create");
  await page.sees("PostgreSQL");
  await page.picture(join(pictures, "templates.png"));
  await visit("template/website");
  await fetched();
  await page.sees("publish a website on the page Ingress");
  await page.press("Manifest file");
  await page.press("Show these settings as a manifest");
  await page.sees('"processes": 128');
  await page.press("Look at what will happen");
  await confirm("Confirm", "cube web is running as web-1");
});
await step("its pages are published", async () => {
  await visit("ingress");
  await page.sees("The way in.");
  await page.fill("Name", "www.example.org");
  await page.fill("Cube with the pages", "web");
  await page.fill("Its port", "8080");
  await page.tick("I have a certificate of my own");
  await page.attach("Certificate", `${proof}.pem`);
  await page.attach("Its private key", `${proof}.key`);
  await page.press("Publish");
  await confirm("Confirm with passkey", "www.example.org");
  await eventually("the pages of nginx", async () => (await visitor("www.example.org")).includes("nginx"), 60_000);
  await page.sees("200 GET www.example.org /");
  await page.picture(join(pictures, "ingress.png"));
});
await step("a database comes from a template", async () => {
  await visit("template/database");
  await fetched();
  await page.sees("ITS DATA IS LOST AT EVERY STOP");
  await page.press("Store a new secret");
  await page.fill("Name of the secret", "db-password");
  await page.press("Make up a random one");
  await page.press("Store it");
  await confirm("Confirm", "the secret db-password is stored");
  await page.press("Look at what will happen");
  await confirm("Confirm", "cube db is running as db-1");
  await page.sees("database system is ready to accept connections", 60_000);
});
await step("a tool box comes from a template", async () => {
  // An image of this name has been accepted before, so there is nothing to fetch.
  await visit("template/tool");
  await page.sees("New Cube: Tool box");
  await page.press("Look at what will happen");
  await confirm("Confirm", "cube tool is running as tool-1");
  await page.sees("ready");
});
await step("a docker run line becomes a Cube", async () => {
  await visit("create");
  await page.fill(
    "Image or docker run line",
    `docker run -d --name cache -p 6379:6379 -e MODE=test ${REDIS} --maxmemory 32mb`,
  );
  await page.press("Fetch and set up");
  await confirm("Confirm", "is being fetched");
  await page.press("Look and accept", 180_000);
  await confirm("Confirm with passkey", "is accepted");
  await page.sees("In a Cube it is redis from the beginning.");
  await page.sees("docker-entrypoint.sh --maxmemory 32mb");
  await page.sees("Opening ports (6379:6379) is a step of its own");
  await page.sees("EVERYTHING IN /data IS LOST AT EVERY STOP");
  await page.picture(join(pictures, "docker.png"));
  await page.press("Start it");
  await confirm("Confirm", "cube cache is running as cache-1");
  await page.sees("Ready to accept connections");
});
await step("a database needs nothing but its password", async () => {
  await visit("create");
  await page.fill("Image or docker run line", `docker run -e POSTGRES_PASSWORD=never-shown ${POSTGRES}`);
  await page.press("Fetch and set up");
  await confirm("Confirm", "is being fetched");
  // The template has led to the same image, so it is accepted already.
  await page.sees("Its password", 180_000);
  await page.sees("EVERYTHING IN /var/lib/postgresql IS LOST AT EVERY STOP");
  await page.picture(join(pictures, "docker-password.png"));
  await page.press("Start it");
  await confirm("Confirm", "the secret postgres-password is stored");
  await confirm("Confirm", "cube postgres is running as postgres-1");
  await page.sees("database system is ready to accept connections", 60_000);
});
await step("the gateway gets other limits", async () => {
  await visit("egress");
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
  await page.sees("Ways in and out");
  await page.press("Everything about this server");
  await page.sees("prototype, not released for operation");
  await page.picture(join(pictures, "overview-all.png"));
});
await step("the audit shows all of it", async () => {
  await visit("audit");
  await page.sees("entries, complete.");
  await page.press("Show more");
  await page.sees("force-end");
  await page.fill("Search", "trust-nobody");
  await page.sees("There is no such entry.");
  await page.fill("Search", "Accept-Image");
  await page.sees("accept-image");
  await page.picture(join(pictures, "audit.png"));
});
for (const [place, words] of [["images", "Trusted image keys"], ["storage", "Key management service"], ["account", "laptop"]]) {
  await step(`the page ${place} opens`, async () => {
    await visit(place);
    await page.sees(words);
  });
}
await step("roles are decided anew, and one ends early", async () => {
  await page.press("Change roles");
  await page.press("Look at what will happen");
  await page.sees("holds exactly these roles already");
  await page.press("Close");
  await page.press("End it");
  await page.sees("Minutes");
  await page.picture(join(pictures, "account.png"));
});
await step("signing out ends the session", async () => {
  await page.press("Sign out");
  await page.sees("Sign in with the passkey of this device.");
  await page.call("Page.reload");
  await page.sees("Sign in with the passkey of this device.");
});
await step("the passkey opens another one", async () => {
  await page.press("Sign in");
  await page.sees("Passkeys");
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
