// Nothing private in the project: npm run check:public
// Looks in every file that git would share for email addresses, public IP addresses, home folders,
// keys and signing identities, then for the words of .private-words: one per line, in a file that
// git ignores, where you list the names of your own servers, products and people. Pictures are
// not read: look at them yourself.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const EXAMPLE_HOST = /(?:^|\.)(?:example\.(?:com|net|org)|example|test|invalid|localhost)$/i;
/// This Mac, private networks and the addresses made for documents.
const isHarmless = ([a, b, c]) =>
  a === 0 || a === 10 || a === 127 || a >= 224 || (a === 172 && b >= 16 && b < 32) || (a === 192 && b === 168) ||
  (a === 169 && b === 254) || (a === 192 && b === 0 && c === 2) || (a === 198 && b === 51 && c === 100) || (a === 203 && b === 0 && c === 113);

const RULES = [
  { what: "email address", find: /[\w.+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}/gi, ok: ([text]) => EXAMPLE_HOST.test(text.split("@")[1]) || /@\dx\.png$/.test(text) },
  { what: "public IP address", find: /(?<![\w.])(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})(?![\w.]*\d)/g, ok: ([, ...parts]) => parts.some((n) => n > 255) || isHarmless(parts.map(Number)) },
  { what: "home folder", find: /\/(?:Users|home)\/(?!(?:me|you|user|runner)\b)[a-z][\w.-]*/gi },
  { what: "private key", find: /-----BEGIN [A-Z ]*PRIVATE KEY/g },
  { what: "key or token", find: /\b(?:gh[pousr]_\w{20,}|github_pat_\w{20,}|gsk_\w{20,}|sk-[\w-]{20,}|AKIA[A-Z0-9]{16}|AIza[\w-]{35}|hf_[A-Za-z0-9]{30,}|[rs]k_live_\w{16,}|xox[abprs]-[\w-]{10,}|eyJ[\w-]{20,}\.[\w-]{20,}\.[\w-]{10,})/g, hide: true },
  { what: "signing identity", find: /\b(?:Developer ID|Apple Development|Apple Distribution)[^:\n]*: [^\n]*\([A-Z0-9]{10}\)|"providerShortName": *"[^"]+"/g, hide: true },
  { what: "signing identity", find: /\b(?:DEVELOPMENT_TEAM|APPLE_TEAM_ID|[tT]eam ?I[dD])\b[^A-Z0-9\n]{1,30}[A-Z0-9]{10}\b/g, hide: true },
  { what: "key of an updater", find: /\bdW50cnVzdGVk[\w+/=]{20,}/g, hide: true },
];
const PRIVATE_FILE = /(?:^|\/)(?:\.env(?:\.[\w-]+)?|\.private-words|id_(?:rsa|ed25519|ecdsa)|[^/]+\.(?:pem|p12|p8|key|cer|mobileprovision))$/;
/// Written by the authors of the licences, who put their addresses there.
const NOT_OURS = new Set(["THIRD-PARTY-NOTICES.md"]);

/// [{ line, what, text }] for one file.
export function findPrivate(text, words = []) {
  const found = [];
  const lineOf = (index) => text.slice(0, index).split("\n").length;
  for (const { what, find, ok, hide } of RULES) {
    for (const match of text.matchAll(find)) {
      if (!ok?.(match)) found.push({ line: lineOf(match.index), what, text: hide ? `${match[0].slice(0, 6)}…` : match[0] });
    }
  }
  text.toLowerCase().split("\n").forEach((line, i) => {
    words.forEach((word, n) => {
      if (line.includes(word)) found.push({ line: i + 1, what: "private word", text: `line ${n + 1} of the list` });
    });
  });
  return found.sort((a, b) => a.line - b.line);
}

export const readWords = (text) => text.split("\n").map((line) => line.trim().toLowerCase()).filter((line) => line && !line.startsWith("#"));

/// { files, words, found: ["path:line  what: text"] }
export function checkPublic(root, list = join(root, ".private-words")) {
  const words = existsSync(list) ? readWords(readFileSync(list, "utf8")) : null;
  const shared = execFileSync("git", ["ls-files", "-co", "--exclude-standard", "-z"], { cwd: root, encoding: "utf8" });
  const files = [...new Set(shared.split("\0"))].filter((path) => path && existsSync(join(root, path)));
  const found = files.flatMap((path) => {
    const inName = findPrivate(path, words ?? []).map(({ what, text }) => `${path}  ${what} in the name: ${text}`);
    if (PRIVATE_FILE.test(path)) inName.push(`${path}  a file that stays on your machine`);
    const bytes = readFileSync(join(root, path));
    if (bytes.subarray(0, 8000).includes(0) || NOT_OURS.has(path)) return inName;
    return [...inName, ...findPrivate(bytes.toString("utf8"), words ?? []).map(({ line, what, text }) => `${path}:${line}  ${what}: ${text}`)];
  });
  return { files: files.length, words: words?.length ?? null, found };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { files, words, found } = checkPublic(fileURLToPath(new URL("..", import.meta.url)), process.argv[2]);
  for (const line of found) console.log(line);
  console.log(`${found.length || "Nothing"} private in ${files} files${words === null ? " (no .private-words file: your own names were not looked for)" : `, with ${words} words of your own`}`);
  process.exitCode = found.length ? 1 : 0;
}
