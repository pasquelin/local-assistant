//! Finds the texts close to a request: by words, by meaning and by example sentences, together.
use std::collections::{HashMap, HashSet};

use crate::{
    language::Language,
    roles::{Input, Meaning, ModelError, Rank, Use},
    words::{is_typo, roots_of},
};

/// Ranks read in each list.
const DEPTH: usize = 60;
/// Weights of the three lists and of the first ranks, tuned on tuning sets only.
const WORDS_SHARE: f32 = 1.0;
const CARDS_SHARE: f32 = 0.5;
const PHRASES_SHARE: f32 = 0.35;
const SMOOTHING: f32 = 5.0;
/// Length of each part of a card given to the model that compares meaning.
const PART_LENGTH: usize = 300;

/// What the search reads about one action or one passage.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub title: String,
    pub purpose: String,
    pub words: String,
    /// Passage of a document, always read in full.
    pub text: String,
    pub phrases: Vec<String>,
}

impl Entry {
    fn card(&self) -> String {
        [self.purpose.trim_end_matches('.'), &self.words]
            .map(|part| part.trim().chars().take(PART_LENGTH).collect::<String>())
            .into_iter()
            .chain([self.text.clone()])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(". ")
    }
}

/// Search by words, without a model.
struct WordIndex {
    language: Language,
    entries: Vec<(HashMap<String, f32>, f32)>,
    uses: HashMap<String, usize>,
}

const TITLE: f32 = 4.0;
const WORDS: f32 = 2.0;
const PURPOSE: f32 = 1.5;
const PHRASES: f32 = 1.0;
/// A long title carries more words: each one counts less.
const LENGTH: f32 = 0.05;
const TYPO: f32 = 0.7;
const SHORTEST_TYPO: usize = 4;

impl WordIndex {
    fn new(entries: &[Entry], language: Language) -> Self {
        let mut uses = HashMap::new();
        let entries = entries
            .iter()
            .map(|entry| {
                let mut weights: HashMap<String, f32> = HashMap::new();
                let mut add = |text: &str, weight: f32| {
                    let roots = roots_of(text, language);
                    let count = roots.len();
                    for root in roots {
                        let known = weights.entry(root).or_default();
                        *known = known.max(weight);
                    }
                    count
                };
                let size = add(&entry.title, TITLE);
                add(&entry.words, WORDS);
                add(&entry.text, WORDS);
                add(&entry.purpose, PURPOSE);
                add(&entry.phrases.join(" "), PHRASES);
                for root in weights.keys() {
                    *uses.entry(root.clone()).or_insert(0) += 1;
                }
                (weights, 1.0 + LENGTH * size as f32)
            })
            .collect();
        Self {
            language,
            entries,
            uses,
        }
    }

    /// Closest known word, and its likeness.
    fn known<'a>(&'a self, root: &'a str) -> (&'a str, f32) {
        if self.uses.contains_key(root) || root.chars().count() < SHORTEST_TYPO {
            return (root, 1.0);
        }
        self.uses
            .iter()
            .filter(|(word, _)| is_typo(root, word))
            .max_by_key(|(word, uses)| (**uses, word.as_str()))
            .map_or((root, 1.0), |(word, _)| (word, TYPO))
    }

    fn find(&self, request: &str) -> Vec<usize> {
        let roots: HashSet<String> = roots_of(request, self.language).into_iter().collect();
        let terms: Vec<(&str, f32)> = roots
            .iter()
            .map(|root| {
                let (word, likeness) = self.known(root);
                let uses = self.uses.get(word).copied().unwrap_or(0);
                // A rare word says the subject better.
                (
                    word,
                    likeness * (1.0 + self.entries.len() as f32 / (1 + uses) as f32).ln(),
                )
            })
            .collect();
        let scores = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, (weights, size))| {
                let sum: f32 = terms
                    .iter()
                    .filter_map(|(word, weight)| weights.get(*word).map(|own| own * weight))
                    .sum();
                (sum > 0.0).then_some((index, sum / size))
            });
        best(scores)
    }
}

/// Indexes from the best score to the lowest. Equal scores keep their first order.
fn best(scores: impl Iterator<Item = (usize, f32)>) -> Vec<usize> {
    let mut scores: Vec<_> = scores.collect();
    scores.sort_by(|(_, one), (_, other)| other.total_cmp(one));
    scores
        .into_iter()
        .take(DEPTH)
        .map(|(index, _)| index)
        .collect()
}

/// Joins lists by their ranks: an entry well placed in several lists comes first.
fn joined(lists: &[(&[usize], f32)]) -> Vec<usize> {
    let mut scores: HashMap<usize, f32> = HashMap::new();
    for (list, share) in lists {
        for (rank, index) in list.iter().enumerate() {
            *scores.entry(*index).or_default() += share / (SMOOTHING + rank as f32);
        }
    }
    let mut scores: Vec<_> = scores.into_iter().collect();
    scores.sort_by(|(one, a), (other, b)| b.total_cmp(a).then(one.cmp(other)));
    scores.into_iter().map(|(index, _)| index).collect()
}

/// Vectors of texts, stored one after the other. An entry counts by its closest text.
struct Vectors {
    owners: Vec<usize>,
    values: Vec<f32>,
}

impl Vectors {
    fn new(
        meaning: &mut dyn Meaning,
        usage: Use,
        texts: &[(usize, &str, &str)],
    ) -> Result<Self, ModelError> {
        let inputs: Vec<_> = texts
            .iter()
            .map(|(_, title, text)| Input::Text { title, text })
            .collect();
        let values = meaning.vectors(usage, &inputs)?.concat();
        Ok(Self {
            owners: texts.iter().map(|(owner, ..)| *owner).collect(),
            values,
        })
    }

    fn find(&self, asked: &[f32]) -> Vec<usize> {
        let mut closest: HashMap<usize, f32> = HashMap::new();
        for (owner, vector) in self
            .owners
            .iter()
            .zip(self.values.chunks_exact(asked.len().max(1)))
        {
            let likeness: f32 = asked.iter().zip(vector).map(|(a, b)| a * b).sum();
            let known = closest.entry(*owner).or_insert(-1.0);
            *known = known.max(likeness);
        }
        let mut closest: Vec<_> = closest.into_iter().collect();
        closest.sort_by_key(|(owner, _)| *owner);
        best(closest.into_iter())
    }
}

struct MeaningIndex {
    model: Box<dyn Meaning + Send>,
    cards: Vectors,
    phrases: Vectors,
}

/// The three lists over the same entries. Documents and actions each have their own search.
pub struct Search {
    entries: Vec<Entry>,
    words: WordIndex,
    meaning: Option<MeaningIndex>,
    rank: Option<(Box<dyn Rank + Send>, usize)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub indexes: Vec<usize>,
    /// The words and another list put the same entry first.
    pub is_sure: bool,
}

impl Search {
    /// Search by words only, without a model.
    #[must_use]
    pub fn by_words(entries: Vec<Entry>, language: Language) -> Self {
        Self {
            words: WordIndex::new(&entries, language),
            entries,
            meaning: None,
            rank: None,
        }
    }

    /// Adds the comparison of meaning. Each text goes once through the model.
    pub fn with_meaning(mut self, mut model: Box<dyn Meaning + Send>) -> Result<Self, ModelError> {
        let cards: Vec<String> = self.entries.iter().map(Entry::card).collect();
        let titled: Vec<_> = self
            .entries
            .iter()
            .zip(&cards)
            .enumerate()
            .map(|(index, (entry, card))| (index, entry.title.as_str(), card.as_str()))
            .collect();
        let phrases: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .flat_map(|(index, entry)| {
                entry
                    .phrases
                    .iter()
                    .map(move |phrase| (index, "", phrase.as_str()))
            })
            .collect();
        let cards = Vectors::new(model.as_mut(), Use::Card, &titled)?;
        let phrases = Vectors::new(model.as_mut(), Use::Phrase, &phrases)?;
        self.meaning = Some(MeaningIndex {
            model,
            cards,
            phrases,
        });
        Ok(self)
    }

    /// Makes a model read the first `count` results again.
    #[must_use]
    pub fn with_rank(mut self, model: Box<dyn Rank + Send>, count: usize) -> Self {
        self.rank = Some((model, count));
        self
    }

    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    pub fn find(&mut self, request: &str, limit: usize) -> Result<Found, ModelError> {
        let words = self.words.find(request);
        let Some(meaning) = &mut self.meaning else {
            let indexes = words.into_iter().take(limit).collect();
            return Ok(Found {
                indexes,
                is_sure: false,
            });
        };
        let mut lists = Vec::with_capacity(2);
        for (usage, vectors) in [(Use::Card, &meaning.cards), (Use::Phrase, &meaning.phrases)] {
            if vectors.owners.is_empty() {
                lists.push(Vec::new());
                continue;
            }
            let asked = meaning
                .model
                .vectors(usage, &[Input::Request(request)])?
                .concat();
            lists.push(vectors.find(&asked));
        }
        let mut indexes = joined(&[
            (&words, WORDS_SHARE),
            (&lists[0], CARDS_SHARE),
            (&lists[1], PHRASES_SHARE),
        ]);
        let first = indexes.first();
        let is_sure = first.is_some()
            && first == words.first()
            && lists.iter().any(|list| list.first() == first);
        // Words and meaning agree: a second reading costs time and changes nothing.
        if let Some((model, count)) = self.rank.as_mut().filter(|_| !is_sure) {
            let read: Vec<usize> = indexes.iter().copied().take(*count).collect();
            let texts: Vec<String> = read
                .iter()
                .map(|index| {
                    let entry = &self.entries[*index];
                    format!("{}. {}", entry.title, entry.card())
                })
                .collect();
            let scores = model.scores(request, &texts)?;
            let again = best(read.iter().copied().zip(scores));
            let rest = indexes.split_off(read.len());
            indexes = joined(&[(&read, 1.0), (&again, 1.0)]);
            indexes.extend(rest);
        }
        indexes.truncate(limit);
        Ok(Found { indexes, is_sure })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, words: &str, phrases: &[&str]) -> Entry {
        Entry {
            title: title.into(),
            words: words.into(),
            phrases: phrases.iter().map(ToString::to_string).collect(),
            ..Entry::default()
        }
    }

    fn library() -> Vec<Entry> {
        vec![
            entry("Extend a loan", "keep longer", &["keep my book longer"]),
            entry("Delete a book", "remove", &["throw away a book"]),
            entry("Add a member", "register person", &["someone new joins"]),
        ]
    }

    /// Compares letters: enough to prove the assembly of the lists.
    struct Letters;

    impl Meaning for Letters {
        fn vectors(&mut self, _: Use, inputs: &[Input]) -> Result<Vec<Vec<f32>>, ModelError> {
            Ok(inputs
                .iter()
                .map(|input| {
                    let text = match input {
                        Input::Request(text) => (*text).to_string(),
                        Input::Text { title, text } => format!("{title} {text}"),
                    };
                    let mut counts = [0.0_f32; 26];
                    for letter in text.to_lowercase().bytes().filter(u8::is_ascii_lowercase) {
                        counts[usize::from(letter - b'a')] += 1.0;
                    }
                    let length = counts.iter().map(|count| count * count).sum::<f32>().sqrt();
                    counts.iter().map(|count| count / length.max(1.0)).collect()
                })
                .collect())
        }
    }

    struct Backwards;

    impl Rank for Backwards {
        fn scores(&mut self, _: &str, texts: &[String]) -> Result<Vec<f32>, ModelError> {
            Ok((0..texts.len()).map(|index| index as f32).collect())
        }
    }

    #[test]
    fn finds_by_words_with_a_mistake() {
        let mut search = Search::by_words(library(), Language::En);
        assert_eq!(search.find("delte the book", 1).unwrap().indexes, [1]);
        assert_eq!(search.find("extend loans", 1).unwrap().indexes, [0]);
        assert!(search.find("weather", 3).unwrap().indexes.is_empty());
    }

    #[test]
    fn is_sure_when_words_and_meaning_agree() {
        let mut search = Search::by_words(library(), Language::En)
            .with_meaning(Box::new(Letters))
            .unwrap();
        let found = search.find("keep my book longer", 3).unwrap();
        assert_eq!(found.indexes[0], 0);
        assert!(found.is_sure);
    }

    #[test]
    fn finds_by_meaning_what_no_word_says() {
        let mut search = Search::by_words(library(), Language::En)
            .with_meaning(Box::new(Letters))
            .unwrap();
        let found = search.find("xyz", 3).unwrap();
        assert_eq!(found.indexes.len(), 3);
        assert!(!found.is_sure);
    }

    #[test]
    fn joins_the_second_reading_and_keeps_the_rest() {
        let mut search = Search::by_words(library(), Language::En)
            .with_meaning(Box::new(Letters))
            .unwrap()
            .with_rank(Box::new(Backwards), 2);
        let mut found = search.find("xyz", 3).unwrap().indexes;
        found.sort_unstable();
        assert_eq!(found, [0, 1, 2]);
    }

    #[test]
    fn works_without_any_entry() {
        let mut search = Search::by_words(Vec::new(), Language::Fr)
            .with_meaning(Box::new(Letters))
            .unwrap();
        assert_eq!(search.find("livre", 3).unwrap(), Found::default());
    }
}
