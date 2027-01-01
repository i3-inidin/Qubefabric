// Asks a language model, played by model.py. Called by pages.mjs, by somebody with a
// passkey.
import { readFile } from "node:fs/promises";
import { join } from "node:path";

/** All of these steps. `service` is the folder of the model. */
export async function assistant({ page, step, visit, confirm, pictures, service }) {
  const connect = async (key) => {
    await page.fill("Address of the service", "https://localhost:9445/v1");
    await page.fill("Model", "small");
    await page.fill("Key", key);
    await page.fill("Run by", "Me, on my own computers");
    await page.fill("Certificate of the service", await readFile(join(service, "service.pem"), "utf8"));
  };
  /** The button below all questions. */
  const submit = () =>
    page.run(() => {
      const all = [...document.querySelectorAll("details button")];
      all.find((one) => one.innerText.trim() === "Look at what will happen").click();
    });
  const ask = async (question, answer) => {
    await page.fill("Question", question);
    await page.press("Ask");
    await page.sees(answer, 60_000);
  };

  await step("a language model is connected", async () => {
    await visit("assistant/model");
    await page.sees("Optional. A language model explains");
    await page.press("Connect one");
    await connect("wrong");
    await submit();
    await page.press("Activate logs for 60 minutes");
    await page.sees("It can suggest a change, and a person decides about it");
    await confirm("Confirm with passkey", "can be asked now");
  });
  await step("why it does not answer is shown", async () => {
    await visit("assistant");
    await page.sees("It cannot change anything.");
    await ask("Is there something", "this key is wrong");
    await visit("assistant/model");
    await page.press("Change it");
    await connect("open-sesame");
    await submit();
    await confirm("Confirm with passkey", "can be asked now");
  });
  await step("its answer stays text", async () => {
    await visit("assistant");
    await ask("And now", "<b>Nothing</b> to say.");
  });
  await step("what it must not suggest is left out", async () => {
    await ask("How do I get rid of page", "It has suggested something that it may not suggest.");
  });
  await step("what it suggests is confirmed by a person", async () => {
    await ask("Should I check something", "It suggests: Check images");
    await page.picture(join(pictures, "assistant.png"));
    await page.press("Look at what will happen");
    await page.press("Activate operation for 60 minutes");
    await confirm("Confirm", "the images are being checked");
  });
}
