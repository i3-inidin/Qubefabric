// The person opens the address that install.sh has shown, and follows its advice.
// Called by vm.sh with this address, a folder for pictures, and "all" or "passkey" if
// this is only about another browser.
import { join } from "node:path";
import { Page } from "../web/browser.mjs";

const [invitation, pictures, extent] = process.argv.slice(2);
const page = await Page.start();
const visit = (place) => page.run((hash) => void (location.hash = hash), place);
const confirm = async (button, answer) => {
  await page.press(button);
  await page.sees(answer, 60_000);
  await page.press("Done");
};
const { origin } = new URL(invitation);
const steps = {
  "the address leads to a new passkey": async () => {
    await page.go(invitation);
    await page.press("Create passkey");
    await page.sees("Sign in with the passkey of this device.");
  },
  "it signs in": async () => {
    await page.press("Sign in");
    await page.sees("New Cube");
  },
  "it says where it is reached": async () => {
    await visit("ingress/address");
    await page.sees(origin.startsWith("https") ? origin : "only reached through a tunnel");
    await page.picture(join(pictures, "address.png"));
    await visit("");
  },
  "both Cubes of the example run": async () => {
    await page.sees("guest");
    await page.sees("web");
    await page.picture(join(pictures, "start.png"));
  },
  "the guest gets no answer": async () => {
    await visit("cube/guest/output");
    await page.sees("no answer", 60_000);
  },
  "the visit is allowed": async () => {
    await visit("connections");
    await page.fill("From", "guest");
    await page.fill("To", "web");
    await page.fill("Port", "8080");
    await page.press("Allow");
    await page.press("Activate connections for 60 minutes");
    await confirm("Confirm with passkey", "is allowed");
  },
  "now the guest gets the page": async () => {
    await visit("cube/guest/output");
    await page.sees("Welcome to nginx", 60_000);
    await page.picture(join(pictures, "guest.png"));
  },
  "the web server gets a kernel of its own": async () => {
    await visit("change/web");
    await page.fill("Label", "L2");
    await page.press("Look at what will happen");
    await page.press("Activate operation for 60 minutes");
    await page.sees("it has a kernel of its own (gVisor)");
    await page.press("Confirm");
    await page.press("Done");
    await visit("cube/web");
    await page.sees("web-2", 120_000);
  },
};
let failed = 0;
const all = Object.entries(steps);
for (const [name, work] of extent === "all" ? all : all.slice(0, 3)) {
  try {
    await work();
    console.log(`  ok    ${name}`);
  } catch (error) {
    failed = 1;
    console.log(`  FAIL  ${name}\n        ${error.message}`);
    const seen = await page.run(() => document.body.innerText).catch(() => "nothing");
    console.log(seen.replace(/^/gm, "        | "));
    break;
  }
}
page.stop();
process.exit(failed);
