// libpandoc at run time where libpandoc-sys found it at build time, for this
// crate's tests (Cargo passes link arguments only to the package asking).
fn main() {
    // the commit `para --version` shows (the release workflow's)
    println!("cargo:rerun-if-env-changed=PARA_COMMIT");
    println!("cargo:rerun-if-env-changed=DEP_PANDOC_RPATH");
    if let Ok(rpath) = std::env::var("DEP_PANDOC_RPATH")
        && !rpath.is_empty()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
    {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{rpath}");
    }
}
