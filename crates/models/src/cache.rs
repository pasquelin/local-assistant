//! Keeps the vectors of the texts in a file: only a new text goes through the model.
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use local_assistant_core::{
    Meaning, ModelError,
    roles::{Input, Use},
};
use sha2::{Digest, Sha256};

type Key = [u8; 32];

/// Above this number, and above this number of times the present list, old vectors are erased.
const MOST_VECTORS: usize = 2000;
const MOST_LISTS: usize = 4;

/// Vectors of one model, for one application.
pub struct CachedMeaning<M> {
    model: M,
    fingerprint: String,
    file: PathBuf,
}

impl<M: Meaning> CachedMeaning<M> {
    pub fn new(model: M, fingerprint: &str, file: PathBuf) -> Self {
        Self {
            model,
            fingerprint: fingerprint.into(),
            file,
        }
    }

    fn key(&self, usage: Use, title: &str, text: &str) -> Key {
        let mut digest = Sha256::new();
        for part in [
            self.fingerprint.as_str(),
            &format!("{usage:?}"),
            title,
            text,
        ] {
            digest.update(part.len().to_le_bytes());
            digest.update(part);
        }
        digest.finalize().into()
    }
}

impl<M: Meaning> Meaning for CachedMeaning<M> {
    fn vectors(&mut self, usage: Use, inputs: &[Input]) -> Result<Vec<Vec<f32>>, ModelError> {
        let keys: Option<Vec<Key>> = inputs
            .iter()
            .map(|input| match input {
                Input::Text { title, text } => Some(self.key(usage, title, text)),
                Input::Request(_) => None,
            })
            .collect();
        // A request is not kept: it belongs to the person.
        let Some(keys) = keys.filter(|keys| !keys.is_empty()) else {
            return self.model.vectors(usage, inputs);
        };
        // One file per use: the cards and the phrases arrive in two calls.
        let file = self
            .file
            .with_extension(format!("{usage:?}.vectors").to_lowercase());
        let mut known = read(&file);
        let (missing, new): (Vec<Key>, Vec<Input>) = keys
            .iter()
            .zip(inputs)
            .filter(|(key, _)| !known.contains_key(*key))
            .map(|(key, input)| (*key, *input))
            .unzip();
        if !new.is_empty() {
            known.extend(missing.into_iter().zip(self.model.vectors(usage, &new)?));
        }
        let vectors: Option<Vec<_>> = keys.iter().map(|key| known.get(key).cloned()).collect();
        let vectors = vectors.ok_or_else(|| ModelError::Other("a vector is missing".into()))?;
        // A file holds one length: another model can give another one.
        known.retain(|_, vector| vector.len() == vectors[0].len());
        // An application can have several lists: one for each role, or for each language.
        let is_too_long = known.len() > MOST_VECTORS.max(keys.len() * MOST_LISTS);
        if is_too_long {
            let own: HashSet<&Key> = keys.iter().collect();
            known.retain(|key, _| own.contains(key));
        }
        if is_too_long || !new.is_empty() {
            // Without this file the start is slower, but right.
            let _ = write(&file, &known);
        }
        Ok(vectors)
    }
}

/// One line per text: the key, then the vector. A damaged file counts as absent.
fn read(file: &Path) -> HashMap<Key, Vec<f32>> {
    fs::read(file)
        .ok()
        .and_then(|bytes| decoded(&bytes))
        .unwrap_or_default()
}

fn decoded(bytes: &[u8]) -> Option<HashMap<Key, Vec<f32>>> {
    let (length, lines) = bytes.split_first_chunk::<4>()?;
    let length = usize::try_from(u32::from_le_bytes(*length))
        .ok()?
        .checked_mul(4)?
        .checked_add(32)?;
    if lines.len() % length != 0 {
        return None;
    }
    lines
        .chunks_exact(length)
        .map(|line| {
            let (key, vector) = line.split_first_chunk::<32>()?;
            let vector = vector
                .as_chunks::<4>()
                .0
                .iter()
                .map(|value| f32::from_le_bytes(*value));
            Some((*key, vector.collect()))
        })
        .collect()
}

fn write(file: &Path, vectors: &HashMap<Key, Vec<f32>>) -> std::io::Result<()> {
    let length = vectors.values().next().map_or(0, Vec::len);
    let mut bytes = Vec::with_capacity(4 + vectors.len() * (32 + 4 * length));
    bytes.extend(u32::try_from(length).unwrap_or_default().to_le_bytes());
    for (key, vector) in vectors {
        bytes.extend(key);
        bytes.extend(vector.iter().flat_map(|value| value.to_le_bytes()));
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // Written beside, then renamed: a stop in the middle leaves the old file.
    let draft = file.with_extension(format!("{}.part", std::process::id()));
    fs::write(&draft, bytes)?;
    fs::rename(draft, file)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;

    struct Counting(Rc<RefCell<usize>>);

    impl Meaning for Counting {
        fn vectors(&mut self, _: Use, inputs: &[Input]) -> Result<Vec<Vec<f32>>, ModelError> {
            *self.0.borrow_mut() += inputs.len();
            Ok(inputs.iter().map(|_| vec![0.5, -1.25]).collect())
        }
    }

    #[test]
    fn asks_the_model_only_for_new_texts() {
        let folder = tempfile::tempdir().unwrap();
        let count = Rc::new(RefCell::new(0));
        let open = |fingerprint| {
            let file = folder.path().join("deep/cards.vectors");
            CachedMeaning::new(Counting(count.clone()), fingerprint, file)
        };
        let text = |text| Input::Text { title: "", text };
        let first = open("a")
            .vectors(Use::Card, &[text("one"), text("two")])
            .unwrap();
        assert_eq!(first, [[0.5, -1.25], [0.5, -1.25]]);
        open("a")
            .vectors(Use::Card, &[text("one"), text("two"), text("three")])
            .unwrap();
        assert_eq!(*count.borrow(), 3);
        open("a")
            .vectors(Use::Card, &[Input::Request("one")])
            .unwrap();
        assert_eq!(*count.borrow(), 4);
        open("b").vectors(Use::Card, &[text("one")]).unwrap();
        assert_eq!(*count.borrow(), 5);
    }

    #[test]
    fn the_phrases_do_not_erase_the_cards() {
        let folder = tempfile::tempdir().unwrap();
        let count = Rc::new(RefCell::new(0));
        let file = folder.path().join("actions");
        let mut cached = CachedMeaning::new(Counting(count.clone()), "a", file);
        for _ in 0..2 {
            for usage in [Use::Card, Use::Phrase] {
                let input = Input::Text {
                    title: "",
                    text: "one",
                };
                cached.vectors(usage, &[input]).unwrap();
            }
            cached.vectors(Use::Phrase, &[]).unwrap();
            cached
                .vectors(
                    Use::Phrase,
                    &[Input::Text {
                        title: "",
                        text: "one",
                    }],
                )
                .unwrap();
        }
        assert_eq!(*count.borrow(), 2);
    }

    #[test]
    fn a_short_list_keeps_a_long_one_and_another_model_replaces_all() {
        struct Sized(usize);
        impl Meaning for Sized {
            fn vectors(&mut self, _: Use, inputs: &[Input]) -> Result<Vec<Vec<f32>>, ModelError> {
                Ok(vec![vec![0.5; self.0]; inputs.len()])
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let kept = |length: usize, texts: &[String]| {
            let inputs: Vec<_> = texts
                .iter()
                .map(|text| Input::Text { title: "", text })
                .collect();
            let file = folder.path().join("actions");
            CachedMeaning::new(Sized(length), &length.to_string(), file)
                .vectors(Use::Card, &inputs)
                .unwrap();
            read(&folder.path().join("actions.card.vectors")).len()
        };
        let long: Vec<String> = (0..100).map(|number| number.to_string()).collect();
        assert_eq!(kept(4, &long), 100);
        assert_eq!(kept(4, &["other".into()]), 101);
        assert_eq!(kept(3, &long[..50]), 50);
    }

    #[test]
    fn a_damaged_file_counts_as_absent() {
        for bytes in [&b""[..], b"abc", b"\x02\0\0\0short", b"\xff\xff\xff\xff1"] {
            assert!(decoded(bytes).unwrap_or_default().is_empty());
        }
    }
}
