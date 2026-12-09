//! Spell checking with the bundled English (United States) Hunspell dictionary, a personal word
//! list kept next to the settings, and words ignored for the rest of the session.

use spellbook::Dictionary;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

static DICT: OnceLock<Dictionary> = OnceLock::new();
static USER: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static IGNORED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn user_file() -> Option<std::path::PathBuf> {
    crate::settings::config_dir().map(|d| d.join("dictionary.txt"))
}

/// Loads the dictionary on a background thread so the window opens at once.
pub fn warm() {
    std::thread::spawn(|| {
        let words: HashSet<String> = user_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default();
        *USER.lock().unwrap() = Some(words);
        DICT.get_or_init(|| {
            Dictionary::new(include_str!("../../../assets/dict/en_US.aff"), include_str!("../../../assets/dict/en_US.dic")).expect("bundled dictionary")
        });
    });
}

pub fn ready() -> bool {
    DICT.get().is_some()
}

fn normalize(word: &str) -> String {
    word.replace(['\u{2019}', '\u{2018}'], "'")
}

/// Words that are never flagged: single letters, words with digits, all-capital words and anything that looks like a web or mail address.
fn skipped(word: &str) -> bool {
    let n = word.chars().count();
    n < 2 || word.chars().any(|c| c.is_ascii_digit() || matches!(c, '_' | '@' | '/' | '\\' | '.')) || (n > 1 && word.chars().all(|c| !c.is_lowercase()))
}

/// True if `word` is not in the dictionary (false while the dictionary is still loading).
pub fn is_wrong(word: &str) -> bool {
    let Some(d) = DICT.get() else { return false };
    if skipped(word) {
        return false;
    }
    let w = normalize(word);
    let lower = w.to_lowercase();
    if USER.lock().unwrap().as_ref().is_some_and(|u| u.contains(&w) || u.contains(&lower)) {
        return false;
    }
    if IGNORED.lock().unwrap().as_ref().is_some_and(|u| u.contains(&w)) {
        return false;
    }
    !d.check(&w)
}

/// Up to `max` suggested spellings.
pub fn suggest(word: &str, max: usize) -> Vec<String> {
    let Some(d) = DICT.get() else { return Vec::new() };
    let mut out = Vec::new();
    d.suggest(&normalize(word), &mut out);
    out.truncate(max);
    out
}

/// Adds a word to the personal word list (saved for next time).
pub fn add(word: &str) {
    let w = normalize(word);
    let mut g = USER.lock().unwrap();
    let set = g.get_or_insert_with(HashSet::new);
    if set.insert(w) {
        if let Some(p) = user_file() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let mut v: Vec<&String> = set.iter().collect();
            v.sort();
            let _ = std::fs::write(p, v.iter().map(|s| format!("{s}\n")).collect::<String>());
        }
    }
}

/// Stops flagging a word until Affice is closed.
pub fn ignore(word: &str) {
    IGNORED.lock().unwrap().get_or_insert_with(HashSet::new).insert(normalize(word));
}

/// The words of a line of text as (first char, end char, word), in character offsets.
pub fn words(text: &str) -> Vec<(usize, usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let is_w = |c: char| c.is_alphabetic() || c.is_ascii_digit() || c == '_';
    let is_ap = |c: char| matches!(c, '\'' | '\u{2019}');
    let mut i = 0;
    while i < chars.len() {
        if !is_w(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len()
            && (is_w(chars[i])
                || (is_ap(chars[i]) && i + 1 < chars.len() && chars[i + 1].is_alphabetic())
                || ((chars[i] == '.' || chars[i] == '@' || chars[i] == '/') && i + 1 < chars.len() && is_w(chars[i + 1])))
        {
            i += 1;
        }
        out.push((start, i, chars[start..i].iter().collect()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words() {
        let w: Vec<String> = words("It's a test, of www.example.com and don't-stop 42x").into_iter().map(|x| x.2).collect();
        assert_eq!(w, vec!["It's", "a", "test", "of", "www.example.com", "and", "don't", "stop", "42x"]);
    }

    #[test]
    fn checks_words() {
        DICT.get_or_init(|| Dictionary::new(include_str!("../../../assets/dict/en_US.aff"), include_str!("../../../assets/dict/en_US.dic")).unwrap());
        assert!(!is_wrong("receive"));
        assert!(is_wrong("recieve"));
        assert!(!is_wrong("NASA"));
        assert!(!is_wrong("don’t"));
        assert!(suggest("recieve", 5).iter().any(|s| s == "receive"));
    }
}
