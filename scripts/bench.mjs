// How long does a dictation take on this Mac? npm run bench
//   npm run bench -- --language fr      the options go to src-tauri/src/bench.rs
//   npm run bench -- /tmp/mine.wav      your own voice, see docs/BENCH.md
// Without a file, the voices of macOS read the texts below. No sound and no text leaves this Mac.
// The first build can download the packages of cargo.

import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/// About 3, 10 and 30 seconds. The bench prints the real length.
const TEXTS = {
  fr: [
    "Je serai en retard de dix minutes, commence sans moi.",
    "Bonjour Camille, merci pour ton message. J'ai relu le document ce matin et tout me semble correct. Je te propose de l'envoyer au client demain, avant midi.",
    "Voici le résumé de la réunion. Nous avons parlé du calendrier, du budget et de la nouvelle page d'accueil. Le calendrier ne change pas, la première version doit être prête à la fin du mois. Pour le budget, il reste une question sur le prix des photos, et Camille va demander un devis. La page d'accueil est trop longue, il faut enlever deux parties et garder un seul bouton. Je prépare une proposition pour jeudi, et nous en parlons ensemble vendredi matin à dix heures.",
  ],
  en: [
    "I will be ten minutes late, please start without me.",
    "Hi Sam, thank you for your message. I read the document again this morning and everything looks right to me. I suggest that we send it to the client tomorrow, before noon.",
    "Here is the summary of the meeting. We talked about the schedule, the budget and the new home page. The schedule does not change, the first version must be ready at the end of the month. For the budget, there is one question left about the price of the pictures, and Sam will ask for a quote. The home page is too long, we have to remove two parts and keep a single button. I will prepare a proposal for Thursday, and we will talk about it together on Friday morning at ten.",
  ],
};
const VOICES = { fr: "Thomas", en: "Samantha" };

const app = fileURLToPath(new URL("../src-tauri", import.meta.url));

/// `only`: the language of the option, if there is one. Whisper would read the other one as this one.
function makeSounds(only) {
  const folder = join(app, "target", "bench");
  mkdirSync(folder, { recursive: true });
  const voices = execFileSync("say", ["-v", "?"], { encoding: "utf8" });
  const wanted = Object.entries(TEXTS).filter(([language]) => !TEXTS[only] || language === only);
  return wanted.flatMap(([language, texts]) => {
    const voice = VOICES[language];
    if (!new RegExp(`^${voice} `, "m").test(voices)) {
      console.log(`The voice ${voice} is not on this Mac: "${language}" is not measured. Add it in System Settings, Accessibility.`);
      return [];
    }
    return texts.map((text, i) => {
      const file = join(folder, `${language}-${[3, 10, 30][i]}s.wav`);
      // 48,000 per second, like most microphones: the conversion is measured too.
      execFileSync("say", ["-v", voice, "-o", file, "--data-format=LEI16@48000", text]);
      return file;
    });
  });
}

const given = process.argv.slice(2);
const at = given.indexOf("--language");
const files = given.some((argument) => argument.endsWith(".wav")) ? [] : makeSounds(at < 0 ? "auto" : given[at + 1]);
const cargo = ["run", "--release", "--locked", "--manifest-path", join(app, "Cargo.toml"), "--example", "bench"];
try {
  execFileSync("cargo", [...cargo, "--", ...given, ...files], { stdio: "inherit" });
} catch (error) {
  if (error.status == null) console.error(error.message);
  process.exitCode = error.status ?? 1;
}
