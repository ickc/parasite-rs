//! The engine: what reads a source into a document and writes a document
//! into an output. A trait, so that the core does not name pandoc's binding;
//! [`Libpandoc`] is the one there is.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::{Error, Result};

/// A document: pandoc's AST.
pub type Document = panir::Pandoc;

/// Whether the site directory is trusted (DESIGN, "Trust"). Given by the
/// caller: nothing in a site can grant it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Untrusted,
    Trusted,
}

/// How a source is read.
#[derive(Clone, Debug)]
pub struct Reader {
    /// pandoc's input format.
    pub format: String,
}

/// How a document is written.
#[derive(Clone, Debug)]
pub struct Writer {
    /// pandoc's output format.
    pub format: String,
    /// pandoc's template, a file.
    pub template: PathBuf,
    /// The template's variables.
    pub variables: BTreeMap<String, String>,
}

pub trait Engine: Send + Sync {
    fn read(&self, source: &[u8], from: &Reader, trust: Trust) -> Result<Document>;
    fn write(&self, doc: &Document, to: &Writer, trust: Trust) -> Result<Vec<u8>>;
    /// What the outputs depend on besides the inputs (pandoc's version): a
    /// new one rebuilds everything.
    fn version(&self) -> String;
}

/// pandoc in this process, through libpandoc-rs. Untrusted, every call runs
/// in libpandoc's directory sandbox (pandoc whole in libpandoc.wasm), which
/// sees only `dirs`, read-only: the site and the theme.
pub struct Libpandoc {
    pub dirs: Vec<PathBuf>,
}

impl Libpandoc {
    /// Every pandoc call passes here, so the trust mode holds by
    /// construction.
    fn pandoc(&self, mut options: Value, input: &[u8], trust: Trust) -> Result<Vec<u8>> {
        if trust == Trust::Untrusted {
            options["sandbox"] = json!({ "read": self.dirs });
        }
        Ok(libpandoc::convert(&options, Some(input))?.bytes)
    }
}

impl Engine for Libpandoc {
    fn read(&self, source: &[u8], from: &Reader, trust: Trust) -> Result<Document> {
        let json = self.pandoc(json!({"from": from.format, "to": "json"}), source, trust)?;
        panir::from_slice(&json).map_err(|e| Error(e.to_string()))
    }

    fn write(&self, doc: &Document, to: &Writer, trust: Trust) -> Result<Vec<u8>> {
        let options = json!({
            "from": "json",
            "to": to.format,
            "standalone": true,
            "wrap": "none",
            "template": to.template,
            "variables": to.variables,
        });
        self.pandoc(options, panir::to_string(doc).as_bytes(), trust)
    }

    fn version(&self) -> String {
        libpandoc::pandoc_version().unwrap_or_default()
    }
}
