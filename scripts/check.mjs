// Is this change good? npm run check runs everything, then says what failed and where.
//   private    nothing private in the files that git would share (check-public.mjs)
//   window     tests/*.test.mjs: the names, the formats, and the windows in WebKit without a window
//   notices    THIRD-PARTY-NOTICES.md is true, and every licence is accepted (notices.mjs)
//   format     cargo fmt
//   lint       cargo clippy, where a warning is an error
//   app        cargo test
// It opens no window, no microphone and no keychain, asks macOS for nothing, and leaves the
// clipboard alone.

import { execFile } from "node:child_process";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { checkPublic } from "./check-public.mjs";
import { checkNotices } from "./notices.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));

const run = (program, args, cwd = root, env = {}) =>
  new Promise((done) => {
    execFile(program, args, { cwd, maxBuffer: 5e7, env: { ...process.env, ...env } }, (error, out, err) => done({ ok: !error, text: `${out}\n${err}`.trim() }));
  });
const cargo = (args, env) => run("cargo", args, join(root, "src-tauri"), env);
/// What stays on this Mac must not go through a proxy: the tests run with one that is not there.
const DEAD_PROXY = { http_proxy: "http://127.0.0.1:1", HTTP_PROXY: "http://127.0.0.1:1", no_proxy: "", NO_PROXY: "" };
const lastLines = (text, count = 40) => text.split("\n").slice(-count).join("\n");

const steps = {
  async private() {
    const { files, found, words } = checkPublic(root);
    return { ok: !found.length, note: `${files} files${words === null ? ", no .private-words file" : ""}`, text: found.join("\n") };
  },
  async window() {
    const files = readdirSync(join(root, "tests")).filter((name) => name.endsWith(".test.mjs"));
    const { ok, text } = await run(process.execPath, ["--test", "--test-reporter=spec", ...files.map((name) => `tests/${name}`)]);
    return { ok, note: `${/^ℹ pass (\d+)/m.exec(text)?.[1] ?? 0} passed`, text: text.split("✖ failing tests:")[1] ?? lastLines(text) };
  },
  async notices() {
    return checkNotices();
  },
  async format() {
    return cargo(["fmt", "--check"]);
  },
  async lint() {
    return cargo(["clippy", "--locked", "--all-targets", "--", "-D", "warnings"]);
  },
  async app() {
    const { ok, text } = await cargo(["test", "--locked"], DEAD_PROXY);
    // The tests that failed come before what cargo compiled.
    const failures = /^failures:\n([\s\S]*?)^test result:/m.exec(text)?.[1];
    return { ok, note: /^test result: .*? (\d+ passed)/m.exec(text)?.[1], text: failures ?? text };
  },
};

const started = Date.now();
const failed = [];
for (const [name, step] of Object.entries(steps)) {
  const { ok, note = "", text = "" } = await step().catch((error) => ({ ok: false, note: "the check itself stopped", text: String(error.stack) }));
  console.log(`${ok ? "ok    " : "FAILED"}  ${name.padEnd(8)}  ${note}`);
  if (!ok) {
    failed.push(name);
    console.log(lastLines(text).replaceAll(/^/gm, "        "));
  }
}
console.log(`\n${failed.length ? `Not good yet: ${failed.join(", ")}.` : "Good."} (${Math.round((Date.now() - started) / 1000)} s)`);
process.exitCode = failed.length ? 1 : 0;
