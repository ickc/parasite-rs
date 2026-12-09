//! The file system, as the trust table has it.

use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use crate::{Error, Result, Trust};

pub(crate) fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |e| Error(format!("{}: {e}", path.display()))
}

/// `path` resolved; untrusted, only inside `root`.
pub(crate) fn confined(root: &Path, path: &Path, trust: Trust) -> Result<PathBuf> {
    let real = path.canonicalize().map_err(io(path))?;
    match trust == Trust::Untrusted && !real.starts_with(root) {
        true => Err(Error(format!("{}: outside the site directory", path.display()))),
        false => Ok(real),
    }
}

/// The files under `dir` (a resolved path), from it, `/`-separated and
/// sorted. Hidden entries, the directories in `skip` and those reached
/// through a symbolic link are left out; untrusted, so is a file that is a
/// link leading out of `root`.
pub(crate) fn walk(root: &Path, dir: &Path, skip: &[PathBuf], trust: Trust) -> Result<Vec<String>> {
    let mut files = Vec::new();
    let mut todo = vec![String::new()];
    while let Some(prefix) = todo.pop() {
        let here = dir.join(&prefix);
        for entry in fs::read_dir(&here).map_err(io(&here))? {
            let entry = entry.map_err(io(&here))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let rel = match prefix.is_empty() {
                true => name,
                false => format!("{prefix}/{name}"),
            };
            let path = entry.path();
            let kind = entry.file_type().map_err(io(&path))?;
            if kind.is_dir() && !skip.contains(&path) {
                todo.push(rel);
            } else if kind.is_file()
                || (kind.is_symlink() && confined(root, &path, trust).is_ok_and(|p| p.is_file()))
            {
                files.push(rel);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The output directory (DESIGN, "Trust"): the builder's if given;
/// trusted, the config's wherever it leads; untrusted, the config's only
/// inside the site and through no symbolic link.
pub(crate) fn output_dir(
    root: &Path,
    configured: &Path,
    given: Option<PathBuf>,
    trust: Trust,
) -> Result<PathBuf> {
    let out = match (given, trust) {
        (Some(o), _) => o,
        (None, Trust::Trusted) => root.join(configured),
        (None, Trust::Untrusted) => {
            let mut p = root.to_path_buf();
            for c in configured.components() {
                let Component::Normal(name) = c else {
                    return Err(Error(format!(
                        "output: {} leaves the untrusted site: trust it (para trust), or give the output (-o)",
                        configured.display()
                    )));
                };
                p.push(name);
                if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                    return Err(Error(format!(
                        "output: {} is a symbolic link in an untrusted site: trust it (para trust), or give the output (-o)",
                        p.display()
                    )));
                }
            }
            p
        }
    };
    fs::create_dir_all(&out).map_err(io(&out))?;
    let out = out.canonicalize().map_err(io(&out))?;
    if root.starts_with(&out) {
        return Err(Error(format!("output: {} holds the site", out.display())));
    }
    Ok(out)
}

/// Write `bytes` to `path` whole or not at all (a new file renamed over
/// it), never through a link at `path`.
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".para-tmp");
    let tmp = PathBuf::from(tmp);
    let _ = fs::remove_file(&tmp);
    let mut f = fs::File::create_new(&tmp).map_err(io(&tmp))?;
    f.write_all(bytes).map_err(io(&tmp))?;
    drop(f);
    fs::rename(&tmp, path).map_err(io(path))
}

/// Copy `src` to `dest` whole or not at all, as [`write_file`].
pub(crate) fn copy_file(src: &Path, dest: &Path) -> Result<()> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(io(dir))?;
    }
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".para-tmp");
    let tmp = PathBuf::from(tmp);
    let _ = fs::remove_file(&tmp);
    fs::copy(src, &tmp).map_err(io(src))?;
    fs::rename(&tmp, dest).map_err(io(dest))
}

/// `$VAR` if set to an absolute path, else `~/fallback`.
pub fn home(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => std::env::home_dir().unwrap_or_default().join(fallback),
    }
}
