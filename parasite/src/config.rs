//! `parasite.toml`: typed, and a field it does not know is an error.

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Config {
    #[serde(default)]
    pub site: SiteConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SiteConfig {
    /// The site's name, on every page.
    #[serde(default)]
    pub title: String,
    /// Where the pages are written, from the site directory. Untrusted:
    /// inside it and not through a symbolic link (DESIGN, "Trust").
    #[serde(default = "output")]
    pub output: PathBuf,
    /// A directory of the site's own theme (its `page.html`, a pandoc
    /// template, and the partials it names); none: the built-in theme.
    pub theme: Option<PathBuf>,
}

impl Default for SiteConfig {
    fn default() -> Self {
        SiteConfig {
            title: String::new(),
            output: output(),
            theme: None,
        }
    }
}

fn output() -> PathBuf {
    "output".into()
}
