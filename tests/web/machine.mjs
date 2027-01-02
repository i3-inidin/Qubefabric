// Somebody uses the screen of a virtual machine. Called by tests/cube/machine.sh with
// the address of an invitation and a folder for pictures. The Cube vm is running.
import { join } from "node:path";
import { Page } from "./browser.mjs";

const [invitation, pictures] = process.argv.slice(2);
const page = await Page.start();
let failed = false;

async function step(name, work) {
  if (failed) return;
  try {
    await work();
    console.log(`  ok    ${name}`);
  } catch (error) {
    failed = true;
    console.log(`  FAIL  ${name}\n        ${error.message}`);
    const seen = await page.run(() => document.body.innerText).catch(() => "nothing");
    console.log(seen.replace(/^/gm, "        | "));
    await page.picture(join(pictures, "failed.png")).catch(() => {});
  }
}
const visit = (place) => page.run((hash) => void (location.hash = hash), place);

await step("somebody signs in", async () => {
  await page.go(invitation);
  await page.press("Create passkey");
  await page.press("Sign in");
  await page.sees("New Cube");
});
await step("the screen of the machine is there", async () => {
  const opened = await page.run(() => {
    const link = document.querySelector('.cube-list a.name[href="#cube/vm"]');
    if (link?.closest("tr")?.cells[1].innerText.trim() !== "VM") return false;
    link.click();
    return true;
  });
  if (!opened) throw new Error("the overview does not identify vm as a virtual machine");
  await page.sees("VM, processors: 1, memory: 256 MiB, disk: 1 GiB");
  await page.press("Screen and keyboard");
  await page.sees("You can look at it.", 30_000);
  const lit = await page.run(() => {
    const canvas = document.querySelector("canvas");
    const { data } = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
    return data.some((value, place) => place % 4 !== 3 && value > 100);
  });
  if (!lit) throw new Error("the picture is dark");
});
await step("a role that somebody does not hold yet can be taken at once", async () => {
  await page.sees("which you do not hold yet");
  await page.press("Activate commands for 60 minutes");
  await page.sees("Give yourself the role commands");
  await page.press("Activate accounts for 60 minutes");
  await page.press("Confirm with passkey");
  await page.finish();
});
await step("the page stays while somebody works with the screen", async () => {
  await page.sees("Click on the screen to use the keyboard.", 30_000);
  await page.run(() => void (document.querySelector("canvas").dataset.same = "yes"));
  // Other pages look again after five seconds.
  await new Promise((done) => setTimeout(done, 12_000));
  const same = await page.run(() => document.querySelector("canvas")?.dataset.same === "yes");
  if (!same) throw new Error("the page has replaced its screen");
});
await step("somebody types on the screen, faster than the machine reads", async () => {
  await page.sees("Click on the screen to use the keyboard.", 30_000);
  await page.click("canvas");
  // There, the machine passes on what it reads. tests/cube/machine.sh looks at that.
  await page.key("F5", "F5", 1);
  // What is written on a key counts, and not its place.
  for (const one of 'Hello: you? z_y "1" | ~ @ 100% (many more keys than it remembers)') await page.key(one);
  await page.key("Enter", "Enter");
});
await step("a key is on the screen at once", async () => {
  await new Promise((done) => setTimeout(done, 3000));
  const look = () => {
    const canvas = document.querySelector("canvas");
    const { data } = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
    return data.filter((value, place) => place % 4 === 0 && value > 100).length;
  };
  const before = await page.run(look);
  const begun = Date.now();
  await page.key("#");
  // The cursor alone changes fewer points than that.
  while (Math.abs((await page.run(look)) - before) < 30 && Date.now() - begun < 5000);
  const time = Date.now() - begun;
  console.log(`        after ${time} ms`);
  if (time > 1500) throw new Error("it takes too long");
  await page.key("Backspace", "Backspace");
});
await step("a whole text can be typed at once", async () => {
  await page.fill("Type a text", "from the field: a long text & more of it, without an end that gets lost");
  await page.press("Type it");
  await page.key("Enter", "Enter");
  await new Promise((done) => setTimeout(done, 3000));
  await page.picture(join(pictures, "machine.png"));
});
await step("its keyboard can be another one, and this browser remembers it", async () => {
  await page.fill("Keyboard of the machine", "German");
  await page.key("ß");
  await visit("cube/vm");
  await page.sees("Screen and keyboard");
  await visit("screen/vm");
  await page.sees("Click on the screen to use the keyboard.", 30_000);
  const chosen = await page.run(() => document.querySelector("main select").value);
  if (chosen !== "de") throw new Error(`it is ${chosen}`);
  await page.fill("Keyboard of the machine", "English (US)");
});
await step("the form for another one is complete", async () => {
  await visit("template/machine");
  await page.sees("Virtual machine");
  await page.press("Operating system");
  await page.fill("Operating system", "AlmaLinux 10");
  await page.sees("The machine fetches this itself from repo.almalinux.org:443.");
  await page.picture(join(pictures, "machine-template.png"));
});
await step("it does not begin without a way to sign in", async () => {
  await page.fill("Name", "other");
  await page.press("Machine");
  await page.press("Look at what will happen");
  const stopped = await page.run(() => {
    const key = [...document.querySelectorAll("textarea")].find((one) => one.validationMessage);
    return key?.checkVisibility() && key.validationMessage.includes("nobody gets into the machine");
  });
  if (!stopped) throw new Error("nobody says that a key or a password is missing");
});
await step("its password can count for SSH as well", async () => {
  await page.fill("First password", "only for this test");
  await page.press("Manifest");
  await page.press("Show these settings as a manifest");
  await page.sees("chpasswd");
  const allowed = () => page.run(() => document.querySelector("pre.output").innerText.includes("ssh_pwauth"));
  if (await allowed()) throw new Error("SSH accepts passwords without having been asked");
  await page.tick("Accept the password over SSH as well");
  await page.press("Show these settings as a manifest");
  await page.sees("ssh_pwauth");
});
await step("before the start, it asks for the way to the disk", async () => {
  await page.press("Look at what will happen");
  await page.sees("Allow other to reach repo.almalinux.org:443");
  await page.press("Activate internet for 60 minutes");
  await page.press("Confirm with passkey");
  await page.sees("repo.almalinux.org:443 is allowed", 60_000);
  await page.finish();
  await page.sees("Start other");
  await page.sees("a virtual machine with 2 processors");
  await page.finish("Cancel");
});
await step("it does not ask again for what is allowed", async () => {
  await page.press("Look at what will happen");
  await page.sees("Start other");
  await page.sees("a virtual machine with 2 processors");
  await page.finish("Cancel");
});
await step("the browser reported no problem", async () => {
  if (page.problems.length > 0) throw new Error(page.problems.join("\n"));
});
page.stop();
process.exitCode = failed ? 1 : 0;
