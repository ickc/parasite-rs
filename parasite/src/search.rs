//! Search: Pagefind's index of the pages, made by Pagefind linked in (its
//! Rust API), from each page's record and the text of its document, as the
//! Python build gave Pagefind its records. In this process: no program is
//! started and no file of the site's is read, so it runs untrusted and
//! without the `subprocess` feature. A step after the build, of the whole
//! site (DESIGN, "Search").

use std::collections::BTreeMap;

use crate::{Error, Result};

/// The search page, as the Python build has it: Pagefind's UI, searching
/// for `?q=` on arrival; `root` is the page's way to the site's root.
pub(crate) fn page(root: &str) -> String {
    format!(
        r#"<div id="search"></div>
<script src="{root}pagefind/pagefind-ui.js"></script>
<script>
window.addEventListener('DOMContentLoaded', function () {{
  var bundle = new URL('{root}pagefind/', document.baseURI).href;
  var base = new URL('{root}', document.baseURI).pathname;
  var ui = new PagefindUI({{element: '#search', bundlePath: bundle, baseUrl: base, showImages: false}});
  var q = new URLSearchParams(window.location.search).get('q');
  if (q) {{ ui.triggerSearch(q); }}
}});
</script>"#
    )
}

/// What Pagefind is told of a page.
pub(crate) struct Entry {
    /// From the site's root (`a/b/`).
    pub url: String,
    pub title: String,
    pub text: String,
    pub tags: Vec<String>,
    pub category: String,
}

/// Pagefind's files (its index and its UI), by their path in `pagefind/`,
/// for `entries` in the language `lang`: one index for the site, as
/// Pagefind searches only the index of the search page's language.
pub(crate) fn index(entries: Vec<Entry>, lang: &str) -> Result<Vec<(String, Vec<u8>)>> {
    use pagefind::api::PagefindIndex;
    use pagefind::options::PagefindServiceConfig;
    let lang = lang.replace('_', "-").to_lowercase();
    let config = PagefindServiceConfig::builder().write_playground(false).build();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .map_err(fail)?;
    runtime.block_on(async {
        let mut index = PagefindIndex::new(Some(config)).map_err(fail)?;
        for e in entries {
            let mut filters = BTreeMap::new();
            let mut content = e.text;
            if !e.tags.is_empty() {
                // the tags are searched too, as words of the page
                content = format!("{content}\n\n{}", e.tags.join(" "));
                let mut tags = e.tags;
                tags.sort();
                filters.insert("tag".to_string(), tags);
            }
            if !e.category.is_empty() {
                filters.insert("category".to_string(), vec![e.category]);
            }
            let title = if e.title.is_empty() {
                e.url.clone()
            } else {
                e.title
            };
            let meta = BTreeMap::from([("title".to_string(), title)]);
            let url = format!("/{}", e.url);
            index
                .add_custom_record(url, content, lang.clone(), Some(meta), Some(filters), None)
                .await
                .map_err(fail)?;
        }
        let files = index.get_files().await.map_err(fail)?;
        Ok(files
            .into_iter()
            .map(|f| (f.filename.to_string_lossy().replace('\\', "/"), f.contents))
            .collect())
    })
}

fn fail(e: impl std::fmt::Display) -> Error {
    Error(format!("search: {e}"))
}
