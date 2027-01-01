// Ways to and from the internet. Called by pages.mjs.
import { join } from "node:path";

/** All of these steps. */
export async function network({ page, step, visit, confirm, pictures, proof }) {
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
    await visit("ingress/ports");
    await page.fill("Port of this server", "8081");
    await page.fill("Leads to the Cube", "page");
    await page.fill("Port of the Cube", "8080");
    await page.press("Open");
    await confirm("Confirm with passkey", "8081");
    await page.sees("→ page:8080");
  });
  await step("one for UDP is opened and closed", async () => {
    await page.fill("Port of this server", "8082");
    await page.fill("Kind", "UDP, single parcels");
    await page.fill("Leads to the Cube", "page");
    await page.fill("Port of the Cube", "5300");
    await page.press("Open");
    await confirm("Confirm with passkey", "8082/udp");
    await page.sees("→ page:5300");
    await page.pressBeside("8082/udp", "Close");
    await confirm("Confirm", "is closed");
  });
  await step("a website is published", async () => {
    await visit("ingress/websites");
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
  await step("its settings are changed", async () => {
    await page.press("Settings");
    await page.fill("Only visitors from these networks", "203.0.113.0/24");
    await page.fill("Largest upload in MiB", "5");
    await page.picture(join(pictures, "website.png"));
    await page.press("Look at the change");
    await confirm("Confirm with passkey", "https://www.example.org is as decided");
  });
  await step("all of it is taken back", async () => {
    await page.press("Remove");
    await confirm("Confirm", "no longer published");
    await visit("ingress/ports");
    await page.press("Close");
    await confirm("Confirm", "is closed");
    await visit("egress");
    await page.press("Withdraw");
    await confirm("Confirm", "no longer");
    await page.sees("Every Cube is cut off from the internet.");
  });
}
