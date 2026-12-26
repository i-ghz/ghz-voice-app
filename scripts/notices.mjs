// Writes THIRD-PARTY-NOTICES.md: npm run notices
// The code of others that ends in the app, each with its licence. The check runs this again with
// --check, and fails when the file is no longer true or when a licence is not in ACCEPTED.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const FILE = join(root, "THIRD-PARTY-NOTICES.md");
const TARGET = "aarch64-apple-darwin";

/// Licences that let you give the app to others, even changed, under the MIT licence for our part.
const ACCEPTED = new Set([
  "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0",
  "ISC", "MIT", "MIT-0", "MPL-2.0", "Unicode-3.0", "Unlicense", "Zlib",
]);

/// "MIT OR (Apache-2.0 AND ISC)": one side of an OR is enough, both sides of an AND are needed.
export function isAccepted(licence) {
  const parts = licence.replaceAll("/", " OR ").match(/\(|\)|[^()\s]+(?: WITH [^()\s]+)?/g) ?? [];
  let at = 0;
  const one = () => {
    if (parts[at] !== "(") return ACCEPTED.has(parts[at++]);
    at += 1;
    const inside = or();
    at += 1;
    return inside;
  };
  const and = () => {
    let ok = one();
    while (parts[at] === "AND") {
      at += 1;
      ok = one() && ok;
    }
    return ok;
  };
  const or = () => {
    let ok = and();
    while (parts[at] === "OR") {
      at += 1;
      ok = and() || ok;
    }
    return ok;
  };
  return parts.length > 0 && or() && at >= parts.length;
}

/// The packages that end in the app, on a Mac with Apple silicon. Not what only builds or tests
/// it, and not the macros, which run while it is built.
function packages() {
  const cargo = (...args) =>
    execFileSync("cargo", [...args, "--locked", "--manifest-path", join(root, "src-tauri/Cargo.toml")], { encoding: "utf8", maxBuffer: 1e9, stdio: ["ignore", "pipe", "pipe"] });
  const tree = cargo("tree", "--target", TARGET, "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}");
  const inApp = new Set(tree.split("\n").map((line) => line.split(" ").slice(0, 2).join(" ")));
  return JSON.parse(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    .packages.filter(({ name, version, source }) => source && inApp.has(`${name} v${version}`))
    .map(({ name, version, license, authors, repository, manifest_path }) => ({ name, version, authors, licence: license ?? "none", url: repository ?? `https://crates.io/crates/${name}`, dir: dirname(manifest_path) }))
    .sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en"));
}

/// Where a package lets us choose, we take MIT, and its text is enough.
function textsIn(dir, licence = "") {
  const files = readdirSync(dir).filter((name) => /^(?:licen[cs]e|copying|copyright|notice|unlicense)/i.test(name) && !/\.(?:rs|html|toml)$/i.test(name));
  const mit = /^[^()]*$/.test(licence) && !/ AND /.test(licence) ? files.filter((name) => /mit/i.test(name)) : [];
  return (mit.length ? mit : files)
    .sort()
    .flatMap((name) => {
      const path = join(dir, name);
      try {
        return [readFileSync(path, "utf8").replaceAll("\r\n", "\n").replaceAll(/[ \t]+$/gm, "").trim()];
      } catch {
        return []; // a folder
      }
    })
    .filter(Boolean);
}

function build() {
  const all = packages();
  const refused = all.filter(({ licence }) => !isAccepted(licence));
  if (refused.length) throw new Error(`Licences to look at: ${refused.map((p) => `${p.name} (${p.licence})`).join(", ")}`);

  const texts = new Map();
  const add = (text, name) => texts.set(text, [...(texts.get(text) ?? []), name]);
  const silent = [];
  for (const { name, version, dir, licence, authors } of all) {
    const found = textsIn(dir, licence);
    for (const text of found) add(text, `${name} ${version}`);
    const by = authors.map((author) => author.replace(/ *<.*>/, "")).join(", ");
    if (!found.length) silent.push(`- ${name} ${version}, ${licence}${by && `, by ${by}`}`);
  }
  const whisper = join(all.find(({ name }) => name === "whisper-rs-sys").dir, "whisper.cpp");
  if (!existsSync(join(whisper, "LICENSE"))) throw new Error("The licence of whisper.cpp is not where it was.");
  for (const text of textsIn(whisper)) add(text, "whisper.cpp and ggml");
  add(readFileSync(join(root, "src/fonts/SchibstedGrotesk-OFL.txt"), "utf8").trim(), "Schibsted Grotesk");

  const table = all.map(({ name, version, licence, url }) => `| [${name}](${url}) | ${version} | ${licence} |`);
  return `# Third-party notices

GHZ Voice is under the [MIT licence](LICENSE). The app also contains the code of others, listed here with their licences. Its icon was drawn for it, and it contains no picture and no sound of others.

\`npm run notices\` writes this file from \`src-tauri/Cargo.lock\`.

No code of another dictation app is in it. Some of its rules for the keys and the paste come from problems that people described to [Handy](https://github.com/cjpais/Handy), [handy-keys](https://github.com/handy-computer/handy-keys) and [OpenWhispr](https://github.com/OpenWhispr/openwhispr), all under MIT.

- [whisper.cpp and ggml](https://github.com/ggml-org/whisper.cpp), MIT: they are inside the package \`whisper-rs-sys\`.
- YaRN, MIT, copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng: a few functions of it are inside ggml.
- No code of [Handy](https://github.com/cjpais/Handy), MIT, copyright (c) 2025 CJ Pais, is in the app. The idea of writing a long dictation in pieces, while the person still talks, comes from it.
- [Schibsted Grotesk](https://github.com/schibsted/schibsted-grotesk), the font of the windows, SIL Open Font License 1.1.
- [The standard library of Rust](https://github.com/rust-lang/rust), MIT or Apache-2.0.
- The packages below, for a Mac with Apple silicon. Where a package lets us choose, we take the MIT licence. For the ones under MPL-2.0, the link leads to their source code, which is used without a change.
- The Whisper models are not in the app. It downloads the one you choose from [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) on Hugging Face. They were made by OpenAI and are under the MIT licence.

| Package | Version | Licence |
| --- | --- | --- |
${table.join("\n")}

## Texts

These packages name their licence, but come without its text. The text of each licence is on [spdx.org](https://spdx.org/licenses/).

${silent.join("\n")}

${[...texts].map(([text, names]) => `### ${names.join(", ")}\n\n\`\`\`text\n${text}\n\`\`\``).join("\n\n")}
`;
}

/// { ok, note }
export function checkNotices() {
  const ok = existsSync(FILE) && readFileSync(FILE, "utf8") === build();
  return { ok, note: ok ? "true for this Cargo.lock" : "no longer true: npm run notices" };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv.includes("--check")) {
    const { ok, note } = checkNotices();
    console.log(`THIRD-PARTY-NOTICES.md is ${note}`);
    process.exitCode = ok ? 0 : 1;
  } else {
    writeFileSync(FILE, build());
  }
}
