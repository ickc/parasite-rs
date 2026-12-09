//! `parasite.toml`: typed, and a field it does not know is an error.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Config {
    #[serde(default)]
    pub site: SiteConfig,
    /// Where the sources are; none: every Markdown file of the site, as
    /// pages, at the URL its path gives.
    #[serde(default)]
    pub collections: Vec<Collection>,
    /// The navigation bar, on every page.
    #[serde(default)]
    pub nav: Vec<NavItem>,
    /// Directories copied to the output as they are: the site's directory
    /// → the output's (`""`: its root).
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct SiteConfig {
    /// The site's name, on every page.
    #[serde(default)]
    pub title: String,
    /// Where the site is served, for the feed and the sitemap.
    #[serde(default)]
    pub url: String,
    /// The feed's description.
    #[serde(default)]
    pub description: String,
    #[serde(default = "lang")]
    pub lang: String,
    /// Where the pages are written, from the site directory. Untrusted:
    /// inside it and not through a symbolic link (DESIGN, "Trust").
    #[serde(default = "output")]
    pub output: PathBuf,
    /// A directory of the site's own theme (its `page.html`, a pandoc
    /// template, and the partials it names); none: the built-in theme,
    /// bootblog4.
    pub theme: Option<PathBuf>,
    /// Raw HTML in every page's head.
    #[serde(default)]
    pub header_includes: String,
    /// Raw HTML at the foot of every page; `{years}` is the years of what
    /// the page shows, from their own dates.
    #[serde(default)]
    pub footer: String,
    /// How many posts the front page, a tag's and a category's page, and
    /// the feed show: the newest.
    #[serde(default = "newest")]
    pub newest: usize,
    /// An RSS feed (`rss.xml`) of the newest posts; needs `url`.
    #[serde(default)]
    pub feed: bool,
    /// A sitemap (`sitemapindex.xml`, a piece a year); needs `url`.
    #[serde(default)]
    pub sitemap: bool,
}

impl Default for SiteConfig {
    fn default() -> Self {
        toml::from_str("").expect("every field has a default")
    }
}

/// A directory of sources.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Collection {
    /// From the site's root (`""`: the whole site).
    pub dir: String,
    /// Where its pages go in the output (`""`: the root): `posts/a/b.md`
    /// with `out = ""` is at `a/b/`.
    #[serde(default)]
    pub out: String,
    /// Its pages are posts: dated, and in the listings and the feed. A
    /// post's directory below `dir` is its category.
    #[serde(default)]
    pub listed: bool,
}

/// A link of the navigation bar, or a menu of them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct NavItem {
    pub text: String,
    /// From the site's root (`about/`; `""`: the front page), or a URL.
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub menu: Vec<NavItem>,
}

fn output() -> PathBuf {
    "output".into()
}

fn lang() -> String {
    "en".into()
}

fn newest() -> usize {
    10
}
