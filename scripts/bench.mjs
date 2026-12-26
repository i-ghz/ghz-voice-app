// How long does a dictation take on this Mac? npm run bench
//   npm run bench -- --language fr      the options go to src-tauri/src/bench.rs
//   npm run bench -- /tmp/mine.wav      your own voice, see docs/BENCH.md
// Without a file, the voices of macOS read the texts below. No sound and no text leaves this Mac.
// The first build can download the packages of cargo.

import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/// About 3, 10 and 30 seconds, then a short last word after a pause, then more than a minute, which
/// is read in pieces. The bench prints the real length. "[[slnc 900]]" is a pause, for `say`.
const NAMES = ["3s", "10s", "30s", "last-word", "long"];
const TEXTS = {
  fr: [
    "Je serai en retard de dix minutes, commence sans moi.",
    "Bonjour Camille, merci pour ton message. J'ai relu le document ce matin et tout me semble correct. Je te propose de l'envoyer au client demain, avant midi.",
    "Voici le résumé de la réunion. Nous avons parlé du calendrier, du budget et de la nouvelle page d'accueil. Le calendrier ne change pas, la première version doit être prête à la fin du mois. Pour le budget, il reste une question sur le prix des photos, et Camille va demander un devis. La page d'accueil est trop longue, il faut enlever deux parties et garder un seul bouton. Je prépare une proposition pour jeudi, et nous en parlons ensemble vendredi matin à dix heures.",
    "On se voit demain matin devant la gare. [[slnc 1200]] Merci.",
    "Bonjour à tous, voici le compte rendu de la semaine. Lundi, nous avons commencé par la page d'accueil, qui était trop lourde sur les petits téléphones. Camille a réduit les images et Sam a retiré deux animations. Mardi, nous avons repris le formulaire de contact, parce que trois clients n'avaient reçu aucune réponse. Le problème venait d'une adresse mal écrite dans les réglages. [[slnc 700]] Jeudi, la réunion a duré plus longtemps que prévu. Nous avons décidé de garder un seul bouton en haut de la page, de changer la couleur du titre et de déplacer le tableau des prix vers le bas. Vendredi, nous avons testé la nouvelle version avec cinq personnes. Quatre ont trouvé le bouton tout de suite. Il faudra donc écrire un texte plus clair. [[slnc 700]] Pour la semaine prochaine, je propose trois sujets. D'abord, terminer les photos du catalogue avec la lumière naturelle du matin. Ensuite, préparer le message qui part aux anciens clients, en deux langues. Enfin, vérifier les factures du mois de novembre avec le comptable, car il manque encore deux reçus de transport. Merci de me répondre avant dimanche soir.",
  ],
  en: [
    "I will be ten minutes late, please start without me.",
    "Hi Sam, thank you for your message. I read the document again this morning and everything looks right to me. I suggest that we send it to the client tomorrow, before noon.",
    "Here is the summary of the meeting. We talked about the schedule, the budget and the new home page. The schedule does not change, the first version must be ready at the end of the month. For the budget, there is one question left about the price of the pictures, and Sam will ask for a quote. The home page is too long, we have to remove two parts and keep a single button. I will prepare a proposal for Thursday, and we will talk about it together on Friday morning at ten.",
    "Please move the meeting to Friday morning. [[slnc 1200]] Thanks.",
    "Hello everyone, here is the report of the week. On Monday, we started with the home page, which was too heavy on small phones. Sam made the images smaller and Camille removed two animations. On Tuesday, we worked on the contact form, because three clients never received an answer. The problem came from an address that was wrong in the settings. [[slnc 700]] On Thursday, the meeting was longer than planned. We decided to keep a single button at the top of the page, to change the colour of the title and to move the table of prices to the bottom. On Friday, we tried the new version with five people. Four of them found the button at once. We have to write a clearer text. [[slnc 700]] For next week, I suggest three subjects. First, finish the pictures of the catalogue with the natural light of the morning. Then, prepare the message for our old clients, in two languages. Finally, check the invoices of November with the accountant, because two receipts are still missing. Please answer me before Sunday evening.",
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
      const file = join(folder, `${language}-${NAMES[i]}.wav`);
      // 48,000 per second, like most microphones: the conversion is measured too.
      execFileSync("say", ["-v", voice, "-o", file, "--data-format=LEI16@48000", text]);
      writeFileSync(file.replace(".wav", ".txt"), text.replaceAll(/\[\[.*?\]\] /g, ""));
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
