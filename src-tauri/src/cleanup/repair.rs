//! "On part mardi, non, plutôt jeudi" → "On part jeudi": what the person took back while talking.
//!
//! Only when the two sides are clearly the same kind of thing: two days, two months, two numbers,
//! or two groups with the same small word in front ("à Paul, non, plutôt à Marie"). In doubt,
//! nothing changes: a wrong word is easier to forgive than a lost one.

use crate::text::words::{spans, Span};

/// Nobody says these for another reason than to correct themselves.
const STRONG: &[&[&str]] = &[
    &["enfin", "non", "plutot"],
    &["ah", "non", "plutot"],
    &["non", "plutot"],
    &["non", "pardon"],
    &["non", "je", "veux", "dire"],
    &["no", "sorry"],
    &["no", "wait"],
    &["no", "actually"],
    &["no", "i", "mean"],
    &["sorry", "i", "mean"],
];
/// These also answer, apologise or explain: only between two days, months or numbers.
const WEAK: &[&[&str]] = &[
    &["je", "veux", "dire"],
    &["i", "mean"],
    &["pardon"],
    &["sorry"],
    &["non"],
    &["no"],
];

const DAYS: &[&str] = &[
    "lundi",
    "mardi",
    "mercredi",
    "jeudi",
    "vendredi",
    "samedi",
    "dimanche",
    "demain",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "tomorrow",
];
/// Without accents. "may" is also a verb.
const MONTHS: &[&str] = &[
    "janvier",
    "fevrier",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "aout",
    "septembre",
    "octobre",
    "novembre",
    "decembre",
    "january",
    "february",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Without "un" and "one", which are also small words.
pub(super) const NUMBERS: &[&str] = &[
    "deux",
    "trois",
    "quatre",
    "cinq",
    "six",
    "sept",
    "huit",
    "neuf",
    "dix",
    "onze",
    "douze",
    "treize",
    "quatorze",
    "quinze",
    "seize",
    "vingt",
    "trente",
    "quarante",
    "cinquante",
    "soixante",
    "cent",
    "mille",
    "two",
    "three",
    "four",
    "five",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "fifteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "hundred",
    "thousand",
];
/// What a number counts. The second name is the one that is compared.
const UNITS: &[(&str, &str)] = &[
    ("h", "h"),
    ("heure", "h"),
    ("heures", "h"),
    ("pm", "pm"),
    ("am", "am"),
    ("euro", "€"),
    ("euros", "€"),
    ("dollars", "$"),
    ("minutes", "min"),
    ("min", "min"),
    ("jours", "j"),
    ("days", "j"),
    ("km", "km"),
    ("kg", "kg"),
];

const DETERMINERS: &[&str] = &[
    "le", "la", "les", "l", "un", "une", "du", "des", "mon", "ma", "mes", "ton", "ta", "tes",
    "son", "sa", "ses", "notre", "votre", "ce", "cet", "cette", "the", "a", "an", "my", "your",
    "his", "her", "our", "their",
];
const PREPOSITIONS: &[&str] = &[
    "à", "chez", "avec", "pour", "dans", "sur", "en", "vers", "par", "to", "with", "at", "for",
    "in", "on", "from", "by",
];
/// With one of these in the group, more than one thing was said.
const LINKS: &[&str] = &[
    "de", "d", "et", "ou", "qui", "que", "and", "or", "of", "that",
];
/// "Je le veux": here "le" is not in front of a name.
const PRONOUNS: &[&str] = &[
    "je", "j", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "ne", "me", "te", "se",
    "lui", "leur", "de", "pour", "sans",
];

/// "Sorry, Tuesday is a holiday" says something new, and so does "deux fois plus".
const GOES_ON: &[&str] = &[
    "est", "sont", "a", "ont", "sera", "seront", "était", "étaient", "is", "are", "was", "were",
    "will", "has", "have", "fois", "times",
];
/// "Lundi, pardon, mardi j'étais malade": without a pause, one of these starts a new idea.
const SUBJECTS: &[&str] = &[
    "je", "j", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "c", "ce", "ça", "le",
    "la", "les", "l", "i", "we", "you", "he", "she", "they", "it", "the",
];
/// What can follow a day when only "pardon" or "no wait" came before it. After anything else,
/// "Tuesday works better" could be a new sentence.
const AFTER_A_DAY: &[&str] = &[
    "à",
    "au",
    "matin",
    "midi",
    "après",
    "soir",
    "prochain",
    "avec",
    "pour",
    "at",
    "morning",
    "afternoon",
    "evening",
    "night",
    "with",
    "for",
];

struct Edit {
    from: usize,
    to: usize,
    write: String,
}

pub fn repair(text: &str) -> String {
    let mut text = text.to_owned();
    // Every turn takes one correction away. Nobody changes their mind more often in a dictation.
    for _ in 0..20 {
        let Some(edit) = first_edit(&text) else { break };
        text.replace_range(edit.from..edit.to, &edit.write);
    }
    text
}

fn first_edit(text: &str) -> Option<Edit> {
    let said = Said {
        text,
        spans: spans(text),
    };
    (1..said.spans.len()).find_map(|at| said.edit(at))
}

struct Said<'a> {
    text: &'a str,
    spans: Vec<Span>,
}

struct Quantity {
    start: usize,
    /// The end of the number, and the end with its unit, in bytes.
    number_end: usize,
    end: usize,
    unit: &'static str,
    minutes: bool,
    /// The last word of it.
    last: usize,
}

impl Said<'_> {
    fn word(&self, i: usize) -> &str {
        self.spans.get(i).map_or("", |span| &span.word)
    }

    /// As it is written, in lower case: "à" is not "a".
    fn written(&self, i: usize) -> String {
        let span = self.spans.get(i);
        span.map_or(String::new(), |s| self.text[s.start..s.end].to_lowercase())
    }

    /// What is between the word `i` and the one after.
    fn gap(&self, i: usize) -> &str {
        let end = self.spans.get(i + 1).map_or(self.text.len(), |s| s.start);
        &self.text[self.spans[i].end..end]
    }

    fn marker(&self, at: usize, list: &[&[&str]]) -> Option<usize> {
        let is_here = |marker: &&&[&str]| {
            (0..marker.len()).all(|k| self.word(at + k) == marker[k])
                && (0..marker.len() - 1).all(|k| is_pause(self.gap(at + k)))
        };
        list.iter().find(is_here).map(|marker| marker.len())
    }

    /// `at`: the first word of "non, plutôt".
    fn edit(&self, at: usize) -> Option<Edit> {
        // "20 %, non": the sign belongs to the number.
        let before = self.gap(at - 1).trim_start_matches([' ', '€', '%']);
        if let Some(length) = self.marker(at, STRONG) {
            let next = at + length;
            // "There is no wait": without a pause, only the clearest ones count.
            let clear = matches!(self.word(next - 1), "plutot" | "pardon");
            let is_rather = self.word(next - 1) == "plutot";
            let paused = before.contains([',', '.', '…']);
            let same_idea = is_pause(before) || is_pause(&before.replacen('.', "", 1));
            if next >= self.spans.len()
                || !(paused || clear)
                || !same_idea
                || !is_pause(self.gap(next - 1))
                || self.is_denied(at)
            {
                return None;
            }
            return self.same_kind(at, next).or_else(|| {
                let one_sentence = is_pause(before);
                let is_whole = self.group_ends(next, is_rather);
                (one_sentence && is_whole)
                    .then(|| self.same_group(at, next))
                    .flatten()
            });
        }
        let next = at + self.marker(at, WEAK)?;
        let is_no = matches!(self.word(at), "non" | "no");
        let after = self.gap(next - 1);
        if next >= self.spans.len()
            || !before.contains(',')
            || !is_pause(before)
            || !is_pause(after)
            || (is_no && !after.contains(','))
            || self.is_denied(at)
            || self.is_an_answer(at)
        {
            return None;
        }
        self.same_kind(at, next)
    }

    /// "The car, no wait, the car is broken", "la voiture, non, plutôt la laisse dehors": the
    /// second group starts something new. Only "plutôt à Marie demain" can go on.
    fn group_ends(&self, next: usize, is_rather: bool) -> bool {
        let is_two = DETERMINERS.contains(&self.written(next + 1).as_str());
        let last = next + if is_two { 2 } else { 1 };
        let after = self.written(last + 1);
        let is_time = DAYS.contains(&after.as_str()) || AFTER_A_DAY.contains(&after.as_str());
        let can_go_on = is_rather && is_time && PREPOSITIONS.contains(&self.written(next).as_str());
        last < self.spans.len() && (!self.goes_on(last) || can_go_on)
    }

    /// "À Paris" and "à pied", "en train" and "en juin" do not take the place of each other.
    fn sort_of(&self, i: usize) -> u8 {
        let word = self.word(i);
        if DAYS.contains(&word) || MONTHS.contains(&word) {
            1
        } else if word.starts_with(|c: char| c.is_ascii_digit())
            || NUMBERS.contains(&word)
            || matches!(word, "midi" | "minuit" | "noon" | "midnight")
        {
            2
        } else if matches!(word, "pied" | "velo" | "cheval" | "foot") {
            3
        } else if ["er", "ir", "re"].iter().any(|end| word.ends_with(end)) {
            4
        } else {
            0
        }
    }

    /// A word follows the word `i`, without a pause.
    fn goes_on(&self, i: usize) -> bool {
        i + 1 < self.spans.len()
            && !self
                .gap(i)
                .contains([',', '.', '!', '?', '…', ';', ':', '\n'])
    }

    /// "Entre lundi et mardi, non, plutôt mercredi": one of them, or both?
    fn is_one_of_two(&self, old: usize) -> bool {
        old > 0 && matches!(self.word(old - 1), "et" | "ou" | "and" | "or")
    }

    fn sentence_start(&self, at: usize) -> usize {
        let ends = |i: &usize| self.gap(*i).contains(['.', '!', '?', '\n']);
        (0..at.saturating_sub(1))
            .rev()
            .find(ends)
            .map_or(0, |i| i + 1)
    }

    /// "Ce n'est pas mardi, non, plutôt jeudi": nothing is taken back here.
    fn is_denied(&self, at: usize) -> bool {
        (self.sentence_start(at)..at).any(|i| {
            matches!(
                self.word(i),
                "n" | "ne" | "pas" | "plus" | "jamais" | "ni" | "not" | "never"
            ) || (self.word(i) == "t" && i > 0 && self.word(i - 1).ends_with('n'))
        })
    }

    /// "Mardi, non, mercredi, oui" and "Tu viens mardi, non, jeudi aussi ?"
    fn is_an_answer(&self, at: usize) -> bool {
        let start = self.sentence_start(at);
        let mut noes = 0;
        for i in start..self.spans.len() {
            match self.word(i) {
                "oui" | "ouais" | "yes" | "yeah" | "aussi" | "too" | "also" | "sais" | "know" => {
                    return true
                }
                "non" | "no" => noes += 1,
                _ => {}
            }
            if i >= at && self.gap(i).contains(['.', '!', '?', '\n']) {
                return noes > 1 || self.gap(i).contains('?');
            }
        }
        noes > 1
    }

    /// Two days, two months or two numbers. "à 14 h, non, plutôt à 15 h" too.
    fn same_kind(&self, at: usize, next: usize) -> Option<Edit> {
        if (next + 1..next + 3).any(|i| GOES_ON.contains(&self.written(i).as_str())) {
            return None;
        }
        let is_new_idea =
            |i: usize| self.goes_on(i - 1) && SUBJECTS.contains(&self.written(i).as_str());
        if (next + 1..next + 5).any(is_new_idea) {
            return None;
        }
        self.same_name(at, next)
            .or_else(|| self.same_quantity(at, next))
            .or_else(|| {
                let small = self.written(next);
                let is_small = PREPOSITIONS.contains(&small.as_str()) || small == "le";
                if !is_small || next + 1 >= self.spans.len() || self.gap(next) != " " {
                    return None;
                }
                let edit = self
                    .same_name(at, next + 1)
                    .or_else(|| self.same_quantity(at, next + 1))?;
                let first = self.spans.iter().position(|s| s.start == edit.from)?;
                (first > 0 && self.written(first - 1) == small).then_some(edit)
            })
    }

    fn same_name(&self, at: usize, next: usize) -> Option<Edit> {
        let (old, new) = (at - 1, next);
        let both = |list: &[&str]| list.contains(&self.word(old)) && list.contains(&self.word(new));
        // "après-demain" and "jeudi-vendredi" are one thing.
        let glued = (old > 0 && self.gap(old - 1) == "-") || self.gap(new) == "-";
        if glued || self.is_one_of_two(old) || !(both(DAYS) || both(MONTHS)) {
            return None;
        }
        // "Le 3 mars, non, plutôt avril": the 3 of April, or some time in April?
        if both(MONTHS) && old > 0 && self.word(old - 1).starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let is_rather = (at..new).any(|i| self.word(i) == "plutot");
        if !is_rather && self.goes_on(new) && !AFTER_A_DAY.contains(&self.written(new + 1).as_str())
        {
            return None;
        }
        let (from, to) = (self.spans[old].start, self.spans[new].end);
        let write = &self.text[self.spans[new].start..to];
        let write = if self.sentence_start(at) == old {
            capital_like(&self.text[from..], write)
        } else {
            write.to_owned()
        };
        Some(Edit { from, to, write })
    }

    fn quantity(&self, i: usize) -> Option<Quantity> {
        let span = self.spans.get(i)?;
        let word = span.word.as_str();
        let digits = word.len() - word.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let unit_of = |word: &str| UNITS.iter().find(|u| u.0 == word).map(|u| u.1);
        let is_number = |i: usize| {
            NUMBERS.contains(&self.word(i))
                || self.word(i).starts_with(|c: char| c.is_ascii_digit())
        };
        let mut it = Quantity {
            start: span.start,
            number_end: span.end,
            end: span.end,
            unit: "",
            minutes: false,
            last: i,
        };
        if digits > 0 && digits < word.len() {
            // "14h", "14h30", "3pm"
            let rest = &word[digits..];
            let letters = rest.trim_end_matches(|c: char| c.is_ascii_digit());
            it.unit = unit_of(letters)?;
            it.minutes = letters.len() < rest.len();
            it.number_end = span.start + digits;
        } else if digits > 0 || NUMBERS.contains(&word) {
            if self.gap(i) == " " {
                if let Some(unit) = unit_of(self.word(i + 1)) {
                    it.unit = unit;
                    it.last = i + 1;
                    it.end = self.spans[i + 1].end;
                }
            }
            if it.unit.is_empty() {
                let gap = self.gap(i);
                for (sign, unit) in [("€", "€"), ("%", "%")] {
                    if gap.trim_start_matches(' ').starts_with(sign) {
                        it.unit = unit;
                        it.end = span.end + gap.find(sign)? + sign.len();
                    }
                }
            }
        } else {
            return None;
        }
        // "14 h 30", "3,5", "1 500", "vingt-cinq": more than one number.
        let after = &self.text[it.end..];
        let gap = &after[..after.find(char::is_alphanumeric).unwrap_or(after.len())];
        if is_number(it.last + 1) && matches!(gap, " " | "-" | "," | "." | ":") {
            if it.unit != "h" || gap != " " || it.minutes {
                return None;
            }
            it.minutes = true;
            it.last += 1;
            it.end = self.spans[it.last].end;
        }
        Some(it)
    }

    /// `at`: the marker. `new`: where the second number starts.
    fn same_quantity(&self, at: usize, new: usize) -> Option<Edit> {
        let new = self.quantity(new)?;
        let first = (at.saturating_sub(3)..at)
            .find(|&i| self.quantity(i).is_some_and(|q| q.last == at - 1))?;
        let old = self.quantity(first)?;
        // Between the number and the marker there is only a pause: "3 £, non, 4" is unknown.
        let pause = &self.text[old.end..self.spans[at].start];
        let is_pause_before = is_pause(pause) || is_pause(&pause.replacen('.', "", 1));
        let alone = first == 0
            || !matches!(self.gap(first - 1), " " | "-" | "," | "." | ":")
            || !self.word(first - 1).ends_with(|c: char| c.is_ascii_digit())
                && !NUMBERS.contains(&self.word(first - 1));
        if !is_pause_before || !alone || self.is_one_of_two(first) {
            return None;
        }
        let mut write = self.text[new.start..new.end].to_owned();
        if new.unit != old.unit && !old.unit.is_empty() {
            // "14 heures, non, plutôt 15" keeps its unit, "14 heures, non, 15 personnes" has two.
            let next = self.word(new.last + 1);
            let ends = !self.gap(new.last).starts_with(' ')
                || ["a", "pour", "dans", "et", "si", "for", "on", "at", "and"].contains(&next);
            if !new.unit.is_empty() || old.minutes || !ends {
                return None;
            }
            write.push_str(&self.text[old.number_end..old.end]);
        }
        Some(Edit {
            from: old.start,
            to: new.end,
            write,
        })
    }

    /// "à Paul, non, plutôt à Marie", "la voiture, non, plutôt le train".
    fn same_group(&self, at: usize, next: usize) -> Option<Edit> {
        let kind = |i: usize| -> Option<String> {
            let word = self.written(i);
            match word.as_str() {
                "au" | "aux" => Some("à".into()),
                w if DETERMINERS.contains(&w) => Some("the".into()),
                w if PREPOSITIONS.contains(&w) => Some(w.to_owned()),
                _ => None,
            }
        };
        let is_determiner = |i: usize| DETERMINERS.contains(&self.written(i).as_str());
        let wanted = kind(next)?;
        let joined = |i: usize| matches!(self.gap(i), " " | "'" | "’" | "-");
        if next + 1 >= self.spans.len() || !joined(next) {
            return None;
        }
        let mut start = at - 1;
        while start > 0 && joined(start - 1) {
            start -= 1;
        }
        let mut same = (start..at).filter(|&i| kind(i).as_ref() == Some(&wanted));
        let old = same.next()?;
        // "le livre de la cuisine, non, plutôt le cahier": which one?
        if same.next().is_some() {
            return None;
        }
        let mut content = old + 1;
        if wanted == "the" {
            if old > 0 && PRONOUNS.contains(&self.written(old - 1).as_str()) {
                return None;
            }
            // "Vendre la maison, non, plutôt la louer": "la" is the house, not a small word.
            let is_verb = |i: usize| {
                let word = self.word(i);
                let is_noun = word.ends_with("ture") || word.ends_with("iere");
                !is_noun && ["er", "ir", "re"].iter().any(|end| word.ends_with(end))
            };
            let new = self.written(next + 1);
            let can_be_pronoun = matches!(self.word(next), "le" | "la" | "les" | "l");
            if (can_be_pronoun && is_verb(next + 1) && !is_verb(old + 1))
                || PRONOUNS.contains(&new.as_str())
                || ["y", "en"].contains(&new.as_str())
            {
                return None;
            }
        } else {
            let is_two = is_determiner(content) && is_determiner(next + 1);
            if is_two {
                content += 1;
            }
            // "Au bureau, non, plutôt à la maison": two places, with or without "la".
            let new = next + if is_determiner(next + 1) { 2 } else { 1 };
            if self.sort_of(content) != self.sort_of(new) {
                return None;
            }
        }
        let words = content..at;
        let is_name = |i: usize| self.text[self.spans[i].start..].starts_with(char::is_uppercase);
        let is_one_thing = words.len() == 1 || (words.len() > 1 && words.clone().all(is_name));
        let has_link = words
            .clone()
            .any(|i| kind(i).is_some() || LINKS.contains(&self.word(i)));
        if !is_one_thing || has_link {
            return None;
        }
        let (from, to) = (self.spans[old].start, self.spans[next].end);
        let write = capital_like(&self.text[from..], &self.text[self.spans[next].start..to]);
        Some(Edit { from, to, write })
    }
}

/// A comma, dots or nothing: the person goes on.
fn is_pause(gap: &str) -> bool {
    let gap = gap.trim();
    gap.is_empty() || matches!(gap, "," | "…" | "..." | ",…")
}

/// `word`, with a capital letter if `model` starts with one.
fn capital_like(model: &str, word: &str) -> String {
    let mut letters = word.chars();
    match letters.next() {
        Some(first) if model.starts_with(char::is_uppercase) => {
            first.to_uppercase().chain(letters).collect()
        }
        _ => word.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_taken_back_goes_away() {
        for (said, written) in [
            (
                "lundi, non pardon mardi, enfin non plutôt mercredi",
                "mercredi",
            ),
            ("de 10 à 20 euros, non, plutôt 30.", "de 10 à 30 euros."),
            ("C'est 20 %, non, plutôt 25 %.", "C'est 25 %."),
            ("We need 3, no, 4 servers.", "We need 4 servers."),
        ] {
            assert_eq!(repair(said), written);
        }
    }

    #[test]
    fn in_doubt_nothing_changes() {
        for said in [
            "",
            "non, plutôt",
            "Mardi, non,",
            "Je vais à Paris avec Paul, non, plutôt à Lyon.",
            "Je le prends, non, plutôt la bleue.",
            "Le numéro est 06 12, non, 13.",
            "C'est la version 2.1, non, 2.2.",
            "J'arrive après-demain, non, plutôt jeudi.",
            "Tu veux du thé ? Non, plutôt du café.",
            "« 日本語 », non, plutôt 🙂",
            "Il faut vendre la maison, non, plutôt la louer.",
            "Il a dit lundi, pardon, mardi j'étais malade.",
            "On se voit entre lundi et mardi, non, plutôt mercredi.",
            "I took the car, no wait, the car is broken.",
            "Range la voiture, non, plutôt la laisse dehors.",
            "Je vais à Paris, non, plutôt à pied.",
        ] {
            assert_eq!(repair(said), said);
        }
    }
}
