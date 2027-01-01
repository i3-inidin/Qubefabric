// People sign in through an identity service, played by provider.py. Called by pages.mjs,
// by somebody with a passkey, and ends like that.
import { readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";

const NAME = "localhost:9444";

/** All of these steps. `service` is the folder of the service. */
export async function outside({ page, step, visit, confirm, pictures, service }) {
  const someone = (sub, name, groups) =>
    writeFile(join(service, "person"), JSON.stringify({ sub, preferred_username: name, groups }));
  /** Chooses roles in the form with this field and sends it off. */
  const submit = (name, roles = []) =>
    page.run(
      (wanted, roles) => {
        const labels = [...document.querySelectorAll("form label")];
        const label = labels.find((one) => one.firstElementChild?.innerText.trim() === wanted);
        const form = label.closest("form");
        for (const box of form.querySelectorAll("input[type=checkbox]")) {
          if (roles.includes(box.value) !== box.checked) box.click();
        }
        form.querySelector("button").click();
      },
      name,
      roles,
    );
  const leave = async () => {
    await visit("account");
    await page.press("Sign out");
    await page.sees("Sign in with the passkey of this device.");
  };
  const byPasskey = async () => {
    await page.press("Sign in");
    await page.sees("Sign out");
    await visit("account/service");
    await page.sees("Optional. Lets people sign in");
  };
  const enter = async () => {
    await page.press(`Sign in with ${NAME}`);
    await page.sees("Sign out");
  };

  await step("an identity service is connected", async () => {
    await visit("account/service");
    await page.sees("Optional. Lets people sign in");
    await page.press("Connect");
    await page.fill("Address of the service", `https://${NAME}`);
    await page.fill("Name of this server there", "server-1");
    await page.fill("Secret", "sword fish");
    await page.fill("Certificate of the service", await readFile(join(service, "service.pem"), "utf8"));
    await submit("Address of the service");
    await page.press("Activate accounts for 60 minutes");
    await confirm("Confirm with passkey", "can vouch for people now");
    await page.sees("No group is let in.");
  });
  await step("nobody gets in by that alone", async () => {
    await someone("1234", "mia@example.org", []);
    await leave();
    await page.press(`Sign in with ${NAME}`);
    await page.sees("does not know mia@example.org yet");
  });
  await step("this person is let in", async () => {
    await byPasskey();
    await page.sees("mia@example.org");
    await page.press("Let one of them in");
    await page.fill("Account", "mia");
    await submit("Account", ["accounts"]);
    await page.press("Activate accounts for 60 minutes");
    await confirm("Confirm with passkey", "can sign in as mia");
    await page.picture(join(pictures, "identity-service.png"));
  });
  await step("and a group", async () => {
    await page.press("Let a group in, or change its roles");
    await page.fill("Name of the group", "operators");
    await submit("Name of the group", ["accounts"]);
    await page.sees("a group cannot give the role accounts");
    await page.finish("Close");
    await submit("Name of the group", ["operation"]);
    await confirm("Confirm with passkey", "members of operators can sign in");
  });
  await step("the person signs in", async () => {
    await leave();
    await enter();
    await visit("account/people");
    await page.sees("mia, you");
  });
  await step("only somebody who has just proven themselves confirms", async () => {
    await writeFile(join(service, "forgetful"), "");
    await visit("account/service");
    await page.press("Let a group in, or change its roles");
    await page.fill("Name of the group", "watchers");
    await submit("Name of the group");
    await page.press("Activate accounts for 60 minutes");
    await page.press(`Confirm with ${NAME}`);
    await page.sees("it did not ask who you are again");
    await page.finish("Close");
    await rm(join(service, "forgetful"));
  });
  await step("then the service confirms it", async () => {
    await submit("Name of the group");
    await confirm(`Confirm with ${NAME}`, "members of watchers can sign in");
  });
  await step("a member of a group gets in and has its roles", async () => {
    await someone("5678", "Ole", ["operators", "others"]);
    await leave();
    await enter();
    await visit("account/people");
    await page.sees("ole, you");
    await page.sees("through operators");
  });
  await step("without the group, nothing is left", async () => {
    await someone("5678", "Ole", []);
    await leave();
    await page.press(`Sign in with ${NAME}`);
    await page.sees("you belong to no group any more that gets in here");
  });
  await step("the service is not needed any more", async () => {
    await byPasskey();
    await page.press("End this");
    await page.press("Activate accounts for 60 minutes");
    await page.sees("what it opened for: mia");
    await confirm("Confirm", "no identity service vouches for anybody any more");
  });
}
