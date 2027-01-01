// Cubes that come from a template, from a line for Docker or from a file. Called by
// pages.mjs.
import { join } from "node:path";
import { eventually } from "./browser.mjs";

const REDIS = "mirror.gcr.io/library/redis@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2";
const POSTGRES =
  "mirror.gcr.io/library/postgres@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5";

/** All of these steps. */
export async function create({ page, step, visit, confirm, fetched, visitor, pictures, proof, busybox }) {
  await step("a web server comes from a template", async () => {
    await visit("create");
    await page.sees("PostgreSQL");
    await page.picture(join(pictures, "templates.png"));
    await visit("template/website");
    await fetched();
    await page.sees("publish a website on the page Ingress");
    await page.press("Manifest");
    await page.press("Show these settings as a manifest");
    await page.sees('"processes": 128');
    await page.press("Look at what will happen");
    await confirm("Confirm", "cube web is running as web-1");
  });
  await step("its pages are published", async () => {
    await visit("ingress/websites");
    await page.sees("The name has to lead to this server");
    await page.fill("Name", "www.example.org");
    await page.fill("Cube with the pages", "web");
    await page.fill("Its port", "8080");
    await page.tick("I have a certificate of my own");
    await page.attach("Certificate", `${proof}.pem`);
    await page.attach("Its private key", `${proof}.key`);
    await page.press("Publish");
    await confirm("Confirm with passkey", "www.example.org");
    await eventually("the pages of nginx", async () => (await visitor("www.example.org")).includes("nginx"), 60_000);
    await page.press("Visits");
    await page.sees("200 GET www.example.org /");
    await page.picture(join(pictures, "ingress.png"));
  });
  await step("a database comes from a template", async () => {
    await visit("template/database");
    await fetched();
    await page.sees("ITS DATA IS LOST AT EVERY STOP");
    await page.press("Variables and files");
    await page.press("Store a new secret");
    await page.fill("Name of the secret", "db-password");
    await page.press("Make up a random one");
    await page.press("Store it");
    await confirm("Confirm", "the secret db-password is stored");
    await page.press("Look at what will happen");
    await confirm("Confirm", "cube db is running as db-1");
    await page.press("Output");
    await page.sees("database system is ready to accept connections", 60_000);
  });
  await step("a tool box comes from a template", async () => {
    // An image of this name has been accepted before, so there is nothing to fetch.
    await visit("template/tool");
    await page.sees("New Cube: Tool box");
    await page.press("Look at what will happen");
    await confirm("Confirm", "cube tool is running as tool-1");
    await page.press("Output");
    await page.sees("ready");
  });
  await step("a docker run line becomes a Cube", async () => {
    await visit("create/docker");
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
    await page.press("Output");
    await page.sees("Ready to accept connections");
  });
  await step("a database needs nothing but its password", async () => {
    await visit("create/docker");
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
    await page.press("Output");
    await page.sees("database system is ready to accept connections", 60_000);
  });
  await step("a Compose file becomes Cubes", async () => {
    await visit("create");
    await page.press("Compose or Kubernetes");
    await page.fill(
      "Content of the file",
      `services:
  greeter:
    image: ${busybox}
    depends_on: [cache]
    command: ["/bin/sh", "-c", "cat /etc/greeting; trap 'exit 0' TERM; while :; do sleep 1; done"]
    configs: [{source: greeting, target: /etc/greeting}]
    healthcheck: {test: [CMD, test, -e, /etc/greeting], interval: 2s}
    ports: ["8080:80"]
  cache:
    image: ${REDIS}
configs:
  greeting: {content: "good evening"}
`,
    );
    await page.press("Read it");
    await page.sees("Each program becomes a Cube.");
    await page.picture(join(pictures, "compose.png"));
    // The one that it needs comes first and is there already.
    await page.sees("is there");
    // Its image has been accepted before.
    await page.press("Set up greeter");
    await page.sees("/etc/greeting");
    await page.sees("Opening ports (8080:80) is a step of its own");
    await page.press("Start it");
    await confirm("Confirm", "cube greeter is running as greeter-1");
    await page.press("Output");
    await page.sees("good evening");
    await page.press("State");
    await eventually("its health", () =>
      page.run(() => [...document.querySelectorAll("dd")].some(({ innerText }) => /^healthy/.test(innerText))),
    );
  });
  await step("a command runs in it", async () => {
    await page.press("Commands");
    await page.fill("Command in the Cube", "cat /etc/greeting /etc/hostname");
    await page.press("Run it");
    await page.press("Activate commands for 60 minutes");
    await confirm("Confirm with passkey", "exit code");
    await page.press("What was run, by whom, and what it said");
    await page.sees("admin in greeter-1: cat /etc/greeting");
    await page.picture(join(pictures, "command.png"));
    // While the record is open, the page does not renew itself.
    await page.press("What was run, by whom, and what it said");
  });
  await step("all its settings can be changed", async () => {
    await page.press("Change");
    await page.press("Variables and files");
    await page.sees("File in the Cube");
    await page.fill("Command", '["/bin/cat", "/etc/greeting"]');
    await page.fill("Content", "good night");
    await page.fill("It runs", "every");
    await page.fill("Minutes", "720");
    await page.fill("It works if", "none");
    await page.fill("Network in Mbit per second", "100");
    await page.picture(join(pictures, "settings.png"));
    await page.press("Look at what will happen");
    await page.sees("now, and every 720 minutes");
    await page.sees("100 Mbit per second in and out");
    await confirm("Confirm", "greeter");
    await page.press("Output");
    await page.sees("good night", 30_000);
    await page.press("State");
    await page.sees("planned");
    await page.sees("starts by itself at its times");
  });
  await step("it also runs in between", async () => {
    await page.press("Run it now");
    await confirm("Confirm", "greeter-3");
    await page.sees("planned");
    await page.picture(join(pictures, "planned.png"));
  });
}
