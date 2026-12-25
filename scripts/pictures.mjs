// Draws the pictures of the README again, from the real windows and invented data: npm run pictures

import { fileURLToPath } from "node:url";
import { webkit } from "playwright";

import { serve } from "./serve.mjs";

const docs = fileURLToPath(new URL("../docs/", import.meta.url));
const { url, stop } = await serve();
const browser = await webkit.launch();

const page = async (path, viewport) => {
  const opened = await browser.newPage({ viewport, deviceScaleFactor: 2 });
  await opened.goto(`${url}${path}`);
  return opened;
};

const main = await page("/", { width: 820, height: 640 });
await main.locator(".history li").first().waitFor();
await main.screenshot({ path: `${docs}window.png` });

const bar = await page("/pill.html", { width: 320, height: 56 });
await bar.locator(".in").waitFor();
await bar.evaluate(() => {
  window.mock.tell("phase", "listening");
  window.mock.tell("level", 0.8);
});
await bar.waitForTimeout(300);
await bar.screenshot({ path: `${docs}bar.png`, omitBackground: true });

await browser.close();
stop();
