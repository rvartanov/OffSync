//! One catalogue for the window and for the messages of the core.

use std::collections::HashMap;
use std::sync::OnceLock;

const NL: &str = include_str!("../../frontend/i18n/nl.json");
const EN: &str = include_str!("../../frontend/i18n/en.json");

type Catalogue = HashMap<String, String>;

fn catalogue(lang: &str) -> &'static Catalogue {
    static CATALOGUES: OnceLock<(Catalogue, Catalogue)> = OnceLock::new();
    let (nl, en) = CATALOGUES.get_or_init(|| {
        let read = |text| serde_json::from_str(text).expect("a catalogue is a flat JSON object");
        (read(NL), read(EN))
    });
    if lang == "en" {
        en
    } else {
        nl
    }
}

/// A message by its key, with its values. The language is chosen when it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
}

impl Msg {
    pub fn new(key: &'static str) -> Self {
        Msg { key, args: Vec::new() }
    }
    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.args.push((name, value.to_string()));
        self
    }
    pub fn text(&self, lang: &str) -> String {
        let template = catalogue(lang).get(self.key).map(String::as_str).unwrap_or(self.key);
        // One pass, so that a title with braces in it is never filled in again.
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            let Some(len) = rest[start..].find('}') else {
                break;
            };
            let name = &rest[start + 1..start + len];
            match self.args.iter().find(|(n, _)| *n == name) {
                Some((_, value)) => out.push_str(value),
                None => out.push_str(&rest[start..=start + len]),
            }
            rest = &rest[start + len + 1..];
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_catalogues_have_the_same_keys_and_values() {
        let (nl, en) = (catalogue("nl"), catalogue("en"));
        let names = |text: &str| {
            let mut found: Vec<String> = text
                .split('{')
                .skip(1)
                .filter_map(|p| p.split('}').next().map(String::from))
                .collect();
            found.sort();
            found
        };
        for (key, text) in nl {
            let other = en.get(key).unwrap_or_else(|| panic!("{key} missing in English"));
            assert_eq!(names(text), names(other), "{key}");
        }
        assert_eq!(nl.len(), en.len());
    }

    #[test]
    fn a_key_stands_in_a_catalogue_once() {
        for text in [NL, EN] {
            let mut seen = std::collections::HashSet::new();
            for key in text.lines().filter_map(|l| l.trim().strip_prefix('"')?.split('"').next()) {
                assert!(seen.insert(key), "{key} is there twice, so one of the two texts is lost");
            }
        }
    }

    #[test]
    fn every_key_the_core_uses_exists() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for dir in [src.join("src"), src.join("../src-tauri/src")] {
            for file in std::fs::read_dir(dir).unwrap().flatten() {
                let text = std::fs::read_to_string(file.path()).unwrap();
                for part in text.split("Msg::new(\"").skip(1) {
                    let key = part.split('"').next().unwrap();
                    if key == "x" {
                        continue;
                    }
                    assert!(catalogue("nl").contains_key(key), "{key} in {:?}", file.path());
                }
            }
        }
    }

    #[test]
    fn a_value_with_braces_is_shown_as_it_is() {
        let msg = Msg { key: "{a} and {b}", args: vec![("a", "{b}".into()), ("b", "two".into())] };
        assert_eq!(msg.text("en"), "{b} and two");
    }
}
