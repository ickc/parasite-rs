//! Languages (DESIGN, "Translations"): a page's versions in the site's
//! other languages, written by hand (`x.en.md` beside `x.md`) or made from
//! it by OpenCC (`convert = "hk2s"`), each beside the page's own output
//! (`index.zh-hans.html`) and linked from the others.

use panir::{Inline, MetaValue, VisitMut};

use crate::Document;

/// A language's own name, for the links between a page's versions, as
/// the Python build named them.
const NAMES: [(&str, &str); 9] = [
    ("en", "English"),
    ("zh", "中文"),
    ("zh-Hant", "繁體中文"),
    ("zh-Hans", "简体中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
];

/// Whether `lang` is `wanted` or more specific (`zh-Hant-HK` is
/// `zh-Hant`), case aside.
pub(crate) fn matches(lang: &str, wanted: &str) -> bool {
    let (l, w) = (lang.to_lowercase(), wanted.to_lowercase());
    l == w || l.starts_with(&format!("{w}-"))
}

/// The language's own name (the most specific known), else its tag.
pub(crate) fn name(lang: &str) -> String {
    let known = NAMES.iter().filter(|n| matches(lang, n.0));
    known
        .max_by_key(|n| n.0.len())
        .map_or(lang.into(), |n| n.1.into())
}

/// The source `path`, if its name ends in one of `langs` (`x.en.md`,
/// any case): its primary's path (`x.md`) and the language as given.
pub(crate) fn split<'a>(
    path: &str,
    mut langs: impl Iterator<Item = &'a String>,
) -> Option<(String, &'a str)> {
    let (dir, file) = path.rsplit_once('/').map_or(("", path), |(d, f)| (d, f));
    let (stem, ext) = file.rsplit_once('.')?;
    let (base, suffix) = stem.rsplit_once('.').filter(|s| !s.0.is_empty())?;
    let lang = langs.find(|l| l.eq_ignore_ascii_case(suffix))?;
    let slash = if dir.is_empty() { "" } else { "/" };
    Some((format!("{dir}{slash}{base}.{ext}"), lang))
}

/// The output `file` (`a/index.html`) of a version in `lang`, beside it:
/// `a/index.zh-hans.html`.
pub(crate) fn versioned(file: &str, lang: &str) -> String {
    match file.rsplit_once('.').filter(|s| !s.1.contains('/')) {
        Some((stem, ext)) => format!("{stem}.{}.{ext}", lang.to_lowercase()),
        None => format!("{file}.{}", lang.to_lowercase()),
    }
}

/// An OpenCC conversion (`hk2s`), from the `opencc` feature's library;
/// without it, none can be made.
pub(crate) struct Converter(#[cfg(feature = "opencc")] ferrous_opencc::OpenCC);

impl Converter {
    #[cfg(feature = "opencc")]
    pub fn new(name: &str) -> Result<Converter, String> {
        use ferrous_opencc::config::BuiltinConfig;
        let config = BuiltinConfig::from_filename(&format!("{name}.json"));
        let config = config.map_err(|_| format!("{name}: not one of OpenCC's conversions"))?;
        let cc = ferrous_opencc::OpenCC::from_config(config).map_err(|e| e.to_string())?;
        Ok(Converter(cc))
    }

    #[cfg(not(feature = "opencc"))]
    pub fn new(_: &str) -> Result<Converter, String> {
        Err("this build has no OpenCC".into())
    }

    pub fn text(&self, text: &str) -> String {
        #[cfg(feature = "opencc")]
        return self.0.convert(text);
        #[cfg(not(feature = "opencc"))]
        text.into()
    }

    /// `doc`'s text and its metadata's strings converted, as the Python
    /// build did; code, URLs, identifiers, raw HTML and links' `href` left
    /// as they are.
    pub fn doc(&self, doc: &mut Document) {
        let mut v = self;
        v.visit_pandoc(doc);
    }

    pub fn meta(&self, value: &mut MetaValue) {
        let mut v = self;
        v.visit_meta_value(value);
    }
}

impl VisitMut for &Converter {
    fn visit_inline(&mut self, x: &mut Inline) {
        match x {
            Inline::Str(s) => *s = self.text(s).into(),
            _ => panir::walk_inline(self, x),
        }
    }

    fn visit_meta_value(&mut self, x: &mut MetaValue) {
        match x {
            MetaValue::MetaString(s) => *s = self.text(s).into(),
            MetaValue::MetaMap(m) => {
                for (_, v) in m.iter_mut().filter(|(k, _)| *k != "href") {
                    self.visit_meta_value(v);
                }
            }
            _ => panir::walk_meta_value(self, x),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_files() {
        assert!(matches("zh-Hant-HK", "zh-hant") && !matches("zh-Hans", "zh-Hant"));
        assert_eq!(name("zh-Hans"), "简体中文");
        assert_eq!(name("zh-HK"), "中文");
        assert_eq!(name("x-y"), "x-y");
        let langs = ["en".to_string(), "zh-Hans".to_string()];
        assert_eq!(
            split("posts/a.b/x.EN.md", langs.iter()),
            Some(("posts/a.b/x.md".into(), "en"))
        );
        assert_eq!(
            split("x.zh-hans.md", langs.iter()),
            Some(("x.md".into(), "zh-Hans"))
        );
        assert_eq!(split("x.fr.md", langs.iter()), None);
        assert_eq!(split("a.en/x.md", langs.iter()), None);
        assert_eq!(split(".en.md", langs.iter()), None);
        assert_eq!(versioned("a/b/index.html", "zh-Hans"), "a/b/index.zh-hans.html");
        assert_eq!(versioned("404.html", "en"), "404.en.html");
    }
}
