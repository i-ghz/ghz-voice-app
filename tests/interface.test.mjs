// The windows, in WebKit without a window, with the pretend app of mock.js behind them.

import assert from "node:assert/strict";
import { after, before, beforeEach, afterEach, test } from "node:test";
import { webkit } from "playwright";

import { serve } from "../scripts/serve.mjs";

let browser;
let server;
let page;
let problems;

before(async () => {
  server = await serve();
  browser = await webkit.launch();
});
after(async () => {
  await browser?.close();
  server?.stop();
});
beforeEach(async () => {
  problems = [];
  page = await browser.newPage({ viewport: { width: 820, height: 680 } });
  page.setDefaultTimeout(3000);
  page.on("pageerror", (error) => problems.push(String(error)));
  // A broken security rule is written there too.
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
});
afterEach(async () => {
  await page.close();
  assert.deepEqual(problems, []);
});

const open = async (tab, scene = "ready") => {
  await page.goto(`${server.url}/?scene=${scene}`);
  await page.getByRole("button", { name: tab, exact: true }).click();
  await page.locator(`nav [aria-current]`, { hasText: tab }).waitFor();
  await page.waitForTimeout(40); // what the page asks when it opens
};
const tell = (event, payload) => page.evaluate(([e, p]) => window.mock.tell(e, p), [event, payload]);
const saved = () => page.evaluate(() => window.mock.app.settings);
const calls = (name) => page.evaluate((n) => window.mock.calls.filter(([c]) => c === n).map(([, args]) => args), name);
const until = async (check) => {
  for (let i = 0; i < 100; i += 1) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  assert.fail(`waited too long for ${check}`);
};

test("no page is wider than its window", async () => {
  for (const width of [820, 390]) {
    await page.setViewportSize({ width, height: 680 });
    for (const scene of ["new", "ready"]) {
      for (const tab of ["Dictations", "Words", "Settings"]) {
        await open(tab, scene);
        const over = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
        assert.ok(over <= 0, `${tab}, ${scene}, ${width}: ${over} pixels too wide`);
      }
    }
  }
});

test("a first start: the model and the permissions, then the way to talk", async () => {
  await open("Dictations", "new");
  const steps = page.locator(".steps li");
  await steps.nth(0).getByRole("button", { name: "Download" }).click();
  await until(async () => (await calls("download_model")).length === 1);
  assert.deepEqual(await calls("download_model"), [{ file: "ggml-large-v3-turbo-q5_0.bin" }]);

  await tell("download", { file: "ggml-large-v3-turbo-q5_0.bin", arrived: 287e6, done: false, problem: null });
  await page.getByText("287 MB of 574 MB").waitFor();
  await steps.nth(0).getByRole("button", { name: "Cancel" }).waitFor();
  await page.evaluate(() => {
    window.mock.app.models[1].installed = true;
    window.mock.app.setup.speech = true;
  });
  // The file is there and macOS prepares it: the step says so until the end, and has no dead button.
  await tell("download", { file: "ggml-large-v3-turbo-q5_0.bin", arrived: 574041195, done: false, problem: null });
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.waitForTimeout(60);
  await steps.nth(0).getByText("macOS prepares it").waitFor();
  assert.equal(await steps.nth(0).getByRole("button").count(), 0);
  await tell("download", { file: "ggml-large-v3-turbo-q5_0.bin", arrived: 0, done: true, problem: null });
  await steps.nth(0).getByText("Done").waitFor();

  for (const [at, name] of [[1, "Allow"], [2, "Open System Settings"]]) {
    await steps.nth(at).getByRole("button", { name }).click();
    await steps.nth(at).getByText("Done").waitFor();
  }
  await steps.nth(3).getByRole("button", { name: "Allow" }).click();
  await page.getByRole("heading", { name: "Hold fn and talk." }).waitFor();
});

test("without the paste, a first start does not ask for Accessibility", async () => {
  await open("Settings", "new");
  await page.evaluate(() => Object.assign(window.mock.app.setup, { microphone: "granted", fn_key: true, speech: true }));
  await page.getByRole("switch", { name: "Paste at the cursor" }).click();
  await until(async () => (await saved()).paste === false);
  await page.getByRole("button", { name: "Dictations", exact: true }).click();
  await page.getByRole("heading", { name: "Hold fn and talk." }).waitFor();
  await page.getByText("Let go, and the text is in the clipboard.").waitFor();
  assert.equal(await page.getByRole("heading", { name: /^Allow System/ }).count(), 0);
});

const setUp = async (change) => {
  await page.evaluate((c) => Object.assign(window.mock.app.setup, c), change);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
};

test("a permission that was taken back is explained, and each one has a way around", async () => {
  await open("Dictations");
  await setUp({ control: "some-apps", fn_key: false });
  await page.getByRole("heading", { name: "Before your next dictation" }).waitFor();
  await page.getByText("what it pastes is then lost").waitFor();
  await page.getByRole("button", { name: "Copy only" }).click();
  await until(async () => (await saved()).paste === false);
  await page.getByRole("button", { name: "Do without fn" }).click();
  await until(async () => (await saved()).hold_key === "");
});

test("on an older macOS, the step has the name that this macOS shows", async () => {
  await open("Dictations", "new");
  await page.evaluate(() => (window.mock.commands.ask_permission = () => null)); // the person says no
  await setUp({ control_page: "Accessibility" });
  const step = page.locator(".steps li", { hasText: "Allow Accessibility" });
  assert.equal(await step.getByText("Override").count(), 0);
  await step.getByRole("button", { name: "Allow" }).click();
  await step.getByText("Already on in System Settings?").waitFor();
});

test("fn that is allowed and still not seen: the app offers to restart", async () => {
  await open("Dictations", "new");
  await page.evaluate(() => (window.mock.commands.ask_permission = () => null));
  const step = page.locator(".steps li", { hasText: "Allow Input Monitoring" });
  assert.equal(await step.getByRole("button", { name: "Restart" }).count(), 0);
  await step.getByRole("button", { name: "Allow" }).click();
  await step.getByRole("button", { name: "Restart" }).click();
  await until(async () => (await calls("restart")).length === 1);
});

test("the steps can be done with the keyboard: a step that is done gives it to the next one", async () => {
  await open("Dictations", "new");
  await setUp({ speech: true });
  const allow = page.locator(".steps li", { hasText: "Allow the microphone" }).getByRole("button");
  await allow.focus();
  await page.keyboard.press("Enter");
  await until(() => page.evaluate(() => document.activeElement.textContent === "Open System Settings"));
});

test("an app that runs from its disk image says where to put it", async () => {
  await open("Dictations");
  await setUp({ misplaced: true });
  await page.getByRole("heading", { name: "Move GHZ Voice to your Applications folder" }).waitFor();
});

test("settings that were lost are explained until the person has read it", async () => {
  await open("Dictations");
  await setUp({ settings_problem: "Your settings could not be read." });
  await page.getByText("Your settings could not be read.").waitFor();
  await page.getByRole("button", { name: "OK", exact: true }).click();
  await page.getByText("Your settings could not be read.").waitFor({ state: "detached" });
});

test("when macOS also uses fn, the page says what for, and leads to the setting", async () => {
  await open("Dictations");
  await setUp({ fn_use: "dictation" });
  await page.getByText("fn also starts the dictation of macOS").waitFor();
  await page.getByRole("button", { name: "Open the keyboard settings" }).click();
  await until(async () => (await calls("ask_permission")).some(({ page }) => page === "keyboard"));
});

test("a message can be read after the bar has closed it, until the next dictation", async () => {
  await open("Dictations");
  await tell("notice", "The text is copied: press Command V.");
  const last = page.getByText(/^Last message, Today, .*: The text is copied: press Command V\.$/);
  await last.waitFor();
  await tell("phase", "listening");
  await last.waitFor({ state: "detached" });
});

test("when the app does not answer, the window says so and tries again", async () => {
  await open("Dictations");
  await page.evaluate(() => {
    const { get_setup } = window.mock.commands;
    window.mock.commands.get_setup = () => {
      window.mock.commands.get_setup = get_setup;
      throw "Something went wrong. Please try again.";
    };
    window.dispatchEvent(new Event("focus"));
  });
  await page.getByRole("status").getByText("Something went wrong.").waitFor();
  await page.getByRole("heading", { name: "Hold fn and talk." }).waitFor();
});

test("a model that is not the chosen one becomes it, when it is the only one", async () => {
  await open("Settings", "new");
  await page.getByRole("button", { name: "Download Base" }).click();
  await page.evaluate(() => (window.mock.app.models[0].installed = true));
  await tell("download", { file: "ggml-base.bin", arrived: 0, done: true, problem: null });
  await until(async () => (await saved()).model === "ggml-base.bin");
});

test("a download that fails says why", async () => {
  await open("Settings", "new");
  await tell("download", { file: "ggml-base.bin", arrived: 5e6, done: false, problem: null });
  await tell("download", { file: "ggml-base.bin", arrived: 0, done: false, problem: "The download stopped." });
  await page.getByRole("status").getByText("The download stopped.").waitFor();
  assert.equal(await page.getByRole("button", { name: "Download Base" }).isEnabled(), true);
  // The message goes away after a few seconds: the step keeps the reason.
  await page.getByRole("button", { name: "Dictations", exact: true }).click();
  const step = page.locator(".steps li").first();
  await step.getByText("The download stopped. Download Whisper").waitFor();
  await step.getByRole("button", { name: "Try again" }).waitFor();
});

test("a word is saved once both sides are written, and can be removed", async () => {
  await open("Words");
  await page.getByRole("button", { name: "Add a word" }).click();
  await page.getByLabel("When it hears, line 3").fill("tory");
  await page.getByLabel("Write, line 3").first().fill("Tauri");
  assert.equal((await saved()).words.length, 2);
  await page.keyboard.press("Tab");
  await until(async () => (await saved()).words.length === 3);
  assert.deepEqual((await saved()).words[2], { heard: "tory", written: "Tauri" });

  await page.getByRole("button", { name: "Add a word" }).click();
  await page.getByLabel("Write, line 4").first().fill("Whisper");
  await page.keyboard.press("Tab");
  await until(async () => (await saved()).words.length === 4);
  assert.deepEqual((await saved()).words[3], { heard: "Whisper", written: "Whisper" });
  await page.getByRole("button", { name: "Remove line 4" }).first().click();
  await until(async () => (await saved()).words.length === 3);

  await page.getByRole("button", { name: "Remove line 1" }).first().click();
  await until(async () => (await saved()).words.length === 2);
  assert.equal((await saved()).words[0].heard, "you ex");
});

test("a click right after typing counts, and the typing is saved too", async () => {
  await open("Words");
  await page.getByLabel("Write, line 1").first().fill("PostgreSQL");
  await page.getByRole("button", { name: "Remove line 2" }).first().click();
  await until(async () => (await saved()).words.length === 1);
  assert.deepEqual((await saved()).words, [{ heard: "post gres", written: "PostgreSQL" }]);
});

test("a list works with the keyboard alone", async () => {
  await open("Settings");
  const language = page.getByRole("combobox", { name: "Language" });
  await language.focus();
  await page.keyboard.type("fr");
  // A download that goes on must not close the list.
  await tell("download", { file: "ggml-base.bin", arrived: 5e6, done: false, problem: null });
  assert.equal(await language.getAttribute("aria-expanded"), "true");
  await page.keyboard.press("Enter");
  await until(async () => (await saved()).language === "fr");
  await page.getByRole("combobox", { name: "Language French" }).waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Escape");
  assert.equal((await saved()).language, "fr");
});

test("an open list closes with Escape after a click, and with a click elsewhere", async () => {
  await open("Settings");
  const language = page.getByRole("combobox", { name: "Language" });
  await language.click();
  await page.keyboard.press("Escape");
  assert.equal(await language.getAttribute("aria-expanded"), "false");
  await language.click();
  await page.getByRole("heading", { name: "Clean-up" }).click({ force: true });
  assert.equal(await language.getAttribute("aria-expanded"), "false");
  await language.click();
  await page.getByRole("option", { name: "French" }).click();
  await until(async () => (await saved()).language === "fr");
});

test("a shortcut is changed by pressing it, and Escape changes nothing", async () => {
  await open("Settings");
  await page.getByRole("button", { name: "Change: Start and stop" }).click();
  await page.keyboard.press("Escape");
  assert.equal((await saved()).toggle_key, "ctrl+alt+d");
  await page.getByRole("button", { name: "Change: Start and stop" }).click();
  await page.keyboard.press("Control+Alt+k");
  await until(async () => (await saved()).toggle_key === "ctrl+alt+k");
  await page.getByRole("button", { name: "Change: Write the last dictation again" }).click();
  await page.getByRole("button", { name: "None" }).click();
  await until(async () => (await saved()).again_key === "");
});

test("a button of the mouse becomes a shortcut, and is only looked for while the person chooses", async () => {
  await open("Settings");
  const picks = async () => (await calls("pick_mouse_button")).map(({ on }) => on);
  await tell("mouse-button", "mouse4"); // nobody waits for it
  await page.getByRole("button", { name: "Change: Start and stop" }).click();
  await page.keyboard.press("Escape");
  await until(async () => (await picks()).join() === "true,false");
  await page.getByRole("button", { name: "Change: Start and stop" }).click();
  await page.evaluate(() => window.dispatchEvent(new Event("focus"))); // after another window
  await until(async () => (await picks()).join() === "true,false,true,true");
  await tell("mouse-button", "mouse5");
  await until(async () => (await saved()).toggle_key === "mouse5");
  assert.equal((await picks()).at(-1), false);
  await page.getByText("Click to start, and click again to stop.").waitFor();
  await page.getByRole("button", { name: "Dictations", exact: true }).click();
  await page.getByText("Or press Front side button to start, and again to stop.").waitFor();
});

test("without a permission for the mouse, one step says so, and there is a way around", async () => {
  await open("Settings");
  await page.getByRole("button", { name: "Change: Start and stop" }).click();
  await tell("mouse-button", "mouse5");
  await until(async () => (await saved()).toggle_key === "mouse5");
  await page.getByRole("button", { name: "Dictations", exact: true }).click();
  await setUp({ mouse: false, control: "refused" });
  const step = page.getByRole("heading", { name: "Allow the button of the mouse" });
  await page.getByRole("heading", { name: /^Allow System/ }).waitFor();
  assert.equal(await step.count(), 0, "the permission to paste is enough");
  await setUp({ control: "granted" });
  await step.waitFor();
  await page.getByRole("button", { name: "Do without the mouse" }).click();
  await until(async () => (await saved()).toggle_key === "");
  assert.equal((await saved()).hold_key, "fn");
  await page.getByRole("button", { name: "Allow", exact: true }).click();
  await page.getByRole("heading", { name: "Hold fn and talk." }).waitFor();
});

test("a refused change is explained, and the old value comes back", async () => {
  await open("Settings");
  await page.evaluate(() => (window.mock.commands.save_settings = () => { throw "Choose another shortcut."; }));
  await page.getByRole("switch", { name: "Paste at the cursor" }).click();
  await page.getByRole("status").getByText("Choose another shortcut.").waitFor();
  await until(() => page.getByRole("switch", { name: "Paste at the cursor" }).isChecked());
});

test("a key goes to the keychain and does not stay in the page", async () => {
  await open("Settings");
  await page.getByRole("radio", { name: "With a service" }).click();
  const key = page.getByLabel("Your key");
  await key.fill("test-key");
  await key.press("Tab");
  await page.getByPlaceholder("Saved in the keychain").waitFor();
  assert.deepEqual(await calls("set_key"), [{ url: "https://api.groq.com/openai/v1", key: "test-key" }]);
  assert.equal(await key.inputValue(), "");
  assert.ok(!(await page.content()).includes("test-key"));
  assert.ok(!JSON.stringify(await saved()).includes("test-key"));
  await page.getByRole("button", { name: "Remove the key" }).click();
  await until(async () => (await calls("set_key")).length === 2);
});

test("the history is shown as text, is searched, and asks before it is erased", async () => {
  await open("Dictations");
  await tell("dictation", { timestamp: 1, raw: "x", cleaned: "<img src=x onerror=alert(1)>", app_name: null, total_ms: 1 });
  await page.getByText("<img src=x onerror=alert(1)>").waitFor();
  assert.equal(await page.locator("main img").count(), 0);

  await page.getByRole("searchbox").fill("jeudi A quinze");
  await until(async () => (await page.locator(".history li").count()) === 1);
  await page.getByText("jeudi à quinze heures devant la gare").first().waitFor();
  await page.getByRole("searchbox").fill("gare");
  await until(async () => (await page.locator(".history li").count()) === 1);

  await page.getByRole("button", { name: "Delete all" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  assert.equal((await calls("forget_all")).length, 0);
  await page.getByRole("button", { name: "Delete all" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await page.getByText("Your last 200 dictations will be here").waitFor();
});

test("without Ollama, the settings say so", async () => {
  await open("Settings");
  await page.getByRole("radio", { name: "A model in Ollama" }).click();
  await page.getByText("Ollama does not answer").waitFor();
  await page.getByRole("button", { name: "Try again" }).waitFor();
});

test("when something is missing, the bar leads to it", async () => {
  await page.setViewportSize({ width: 320, height: 56 });
  await page.goto(`${server.url}/pill.html?scene=new`);
  const bar = page.locator(".in");
  await bar.getByText("or hold fn").waitFor();
  await tell("notice", "There is no model yet.");
  await bar.getByRole("button", { name: "Fix" }).click();
  assert.equal((await calls("open_main")).length, 1);
  await bar.getByRole("button", { name: "Talk" }).waitFor();

  // A message that is closed before the answer does not come back, and the next one is itself.
  await tell("notice", "First.");
  await tell("phase", "starting");
  await tell("phase", "listening");
  await page.waitForTimeout(40);
  await bar.getByText("Listening", { exact: true }).waitFor();
  await tell("phase", "idle");
  assert.equal(await bar.getByRole("button", { name: "Fix" }).count(), 0);
  await page.evaluate(() => Object.assign(window.mock.app.setup, { microphone: "granted", control: "granted", fn_key: true, speech: true }));
  await tell("notice", "Second.");
  await page.waitForTimeout(40);
  await bar.getByRole("button", { name: "Close" }).waitFor();
});

test("the main window has the steps ready, unless the person is using it", async () => {
  await open("Words", "new");
  await page.evaluate(() => (document.hasFocus = () => true));
  await tell("notice", "There is no model yet.");
  await page.waitForTimeout(60);
  assert.equal(await page.locator("nav [aria-current]").textContent(), "Words");
  await page.evaluate(() => (document.hasFocus = () => false));
  await tell("notice", "There is no model yet.");
  await page.getByRole("heading", { name: "Before your first dictation" }).waitFor();
});

test("the bar follows a dictation", async () => {
  await page.setViewportSize({ width: 320, height: 56 });
  await page.goto(`${server.url}/pill.html`);
  const bar = page.locator(".in");
  await bar.getByText("or hold fn").waitFor();
  await tell("phase", "starting");
  await bar.getByText("Starting", { exact: true }).waitFor();
  await tell("phase", "listening");
  await tell("level", 0.7);
  await bar.getByText("Listening", { exact: true }).waitFor();
  await tell("hands-free", null);
  await bar.getByText("Listening, hands free").waitFor();
  await bar.getByRole("button", { name: "Stop" }).click();
  assert.equal((await calls("toggle_dictation")).length, 1);
  await tell("phase", "writing");
  await bar.getByText("Writing").waitFor();
  // A key that is let go before the microphone is open.
  await tell("phase", "starting");
  await tell("hands-free", null);
  await tell("phase", "listening");
  await bar.getByText("Listening, hands free").waitFor();
  await tell("phase", "writing");
  await tell("notice", "No words were heard. Try again, or check the microphone in Settings.");
  await tell("phase", "idle");
  await bar.getByText("No words were heard. Try again, or check the microphone in Settings.").waitFor();
  await bar.getByRole("button", { name: "Close" }).click();
  await bar.getByRole("button", { name: "Talk" }).waitFor();
});
