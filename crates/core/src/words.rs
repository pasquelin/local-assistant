//! Words of a text, reduced to a root, and spelling mistakes.
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::language::Language;

const EMPTY_FR: &str = "a ai au aux avec ce ces cet cette dans de des du elle en est et il ils je l la le les leur lui ma mais me mes moi mon ne nos notre nous on ou par pas peux peut pour qu que quel quelle quels quelles qui s sa se ses son sont sur ta te tes toi ton tu un une veux voudrais vos votre vous y d j n c t m faut stp svp";
const EMPTY_EN: &str = "a an and are as at be by can could do does for from i in is it its me my of on or our please s that the their them these this those to us want we what which will with would you your";

const ENDINGS_FR: [&str; 11] = [
    "ations", "ation", "euses", "euse", "ees", "ee", "er", "ez", "es", "e", "",
];
const ENDINGS_EN: [&str; 9] = ["ations", "ation", "ings", "ing", "ed", "es", "s", "e", ""];

const SHORTEST_ROOT: usize = 3;

fn without_ending<'a>(word: &'a str, endings: &[&str]) -> &'a str {
    endings
        .iter()
        .find_map(|ending| word.strip_suffix(ending))
        .unwrap_or(word)
}

/// « nommer » and « nomme » end differently once cut: a double letter becomes simple.
fn without_double<'a>(root: &'a str, letters: &str) -> &'a str {
    let mut last = root.chars().rev();
    match (last.next(), last.next()) {
        (Some(one), Some(other)) if one == other && letters.contains(one) => {
            &root[..root.len() - one.len_utf8()]
        }
        _ => root,
    }
}

fn singular_fr(word: &str) -> &str {
    if word.ends_with("aux") || word.ends_with("eux") {
        return &word[..word.len() - 1];
    }
    word.strip_suffix('s')
        .filter(|rest| !rest.ends_with('s'))
        .unwrap_or(word)
}

/// Root of a word: brings « supprimées » near « supprimer », "deleting" near "delete".
fn root_of(word: String, language: Language) -> String {
    if word.chars().count() < 4 || word.chars().any(|letter| letter.is_ascii_digit()) {
        return word;
    }
    let root = match language {
        Language::Fr => {
            without_double(without_ending(singular_fr(&word), &ENDINGS_FR), "lnt").to_string()
        }
        Language::En => match word.strip_suffix("ies") {
            Some(start) => format!("{start}y"),
            None => without_double(without_ending(&word, &ENDINGS_EN), "bdglmnprt").to_string(),
        },
    };
    if root.chars().count() >= SHORTEST_ROOT {
        root
    } else {
        word
    }
}

/// Useful roots of a text: no accent, no capital, no empty word. `extendLoan` counts as two words.
pub fn roots_of(text: &str, language: Language) -> Vec<String> {
    let mut plain = String::with_capacity(text.len());
    let mut after_small = false;
    for letter in text.chars() {
        if after_small && letter.is_uppercase() {
            plain.push(' ');
        }
        after_small = letter.is_lowercase();
        plain.extend(letter.to_lowercase());
    }
    let plain: String = plain
        .nfd()
        .filter(|letter| !is_combining_mark(*letter))
        .collect();
    let empty = if language == Language::Fr {
        EMPTY_FR
    } else {
        EMPTY_EN
    };
    plain
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty() && !empty.split(' ').any(|known| known == *word))
        .map(|word| root_of(word.to_string(), language))
        .collect()
}

/// One letter changed, added, removed, or two letters exchanged.
pub fn is_typo(one: &str, other: &str) -> bool {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    if one.len().abs_diff(other.len()) > 1 || one == other {
        return false;
    }
    let start = one.iter().zip(&other).take_while(|(a, b)| a == b).count();
    let most = one.len().min(other.len()) - start;
    let end = one
        .iter()
        .rev()
        .zip(other.iter().rev())
        .take(most)
        .take_while(|(a, b)| a == b)
        .count();
    let (left, right) = (
        &one[start..one.len() - end],
        &other[start..other.len() - end],
    );
    let is_exchange = left.len() == 2 && left.iter().eq(right.iter().rev());
    left.len().max(right.len()) <= 1 || is_exchange
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brings_the_forms_of_a_word_together() {
        for (one, other, language) in [
            ("supprimées", "supprimer", Language::Fr),
            ("prolongation", "prolonger", Language::Fr),
            ("nouveaux", "nouveau", Language::Fr),
            ("deleting", "delete", Language::En),
            ("copies", "copy", Language::En),
        ] {
            assert_eq!(
                roots_of(one, language),
                roots_of(other, language),
                "{one} {other}"
            );
        }
    }

    #[test]
    fn cuts_the_name_of_an_action_and_drops_empty_words() {
        assert_eq!(
            roots_of("extendLoan of the book", Language::En),
            ["extend", "loan", "book"]
        );
    }

    #[test]
    fn accepts_one_mistake_only() {
        assert!(is_typo("lirve", "livre"));
        assert!(is_typo("livr", "livre"));
        assert!(!is_typo("livre", "livre"));
        assert!(!is_typo("lvr", "livre"));
    }
}
