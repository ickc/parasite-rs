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
            match walked(root, &path, kind, skip, trust) {
                Some(true) => todo.push(rel),
                Some(false) => files.push(rel),
                None => {}
            }
        }
    }
    files.sort();
    Ok(files)
}

/// What [`walk`] makes of the entry at `path` (not hidden), of the kind
/// `kind` (not followed): a directory it enters (`true`), a file it gives
/// (`false`), or neither.
fn walked(root: &Path, path: &Path, kind: fs::FileType, skip: &[PathBuf], trust: Trust) -> Option<bool> {
    if kind.is_dir() && !skip.contains(&path.to_path_buf()) {
        Some(true)
    } else if kind.is_file() || (kind.is_symlink() && confined(root, path, trust).is_ok_and(|p| p.is_file()))
    {
        Some(false)
    } else {
        None
    }
}

/// The file `rel` (`/`-separated) under `dir` if [`walk`] of `dir` would
/// give it, by the same rule, without walking: each directory on the way
/// one it enters, and the file one it gives; resolved.
pub(crate) fn walked_file(
    root: &Path,
    dir: &Path,
    rel: &str,
    skip: &[PathBuf],
    trust: Trust,
) -> Option<PathBuf> {
    let names: Vec<&str> = rel.split('/').collect();
    let mut path = dir.to_path_buf();
    for (i, name) in names.iter().enumerate() {
        if name.is_empty() || name.starts_with('.') {
            return None;
        }
        path.push(name);
        let kind = fs::symlink_metadata(&path).ok()?.file_type();
        let last = i + 1 == names.len();
        if walked(root, &path, kind, skip, trust)? == last {
            return None;
        }
    }
    path.canonicalize().ok()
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
    // resolved, not made: a build makes it (an editor's preview writes
    // nothing into the site)
    let out = resolved(&out)?;
    if root.starts_with(&out) {
        return Err(Error(format!("output: {} holds the site", out.display())));
    }
    Ok(out)
}

/// `path` resolved, whether it exists or not: its deepest part that exists
/// resolved, and the rest after it (`..` taking a name off, as no link is
/// among names that do not exist).
fn resolved(path: &Path) -> Result<PathBuf> {
    let mut there = path;
    let mut rest = Vec::new();
    while !there.exists() {
        let (Some(parent), Some(name)) = (there.parent(), there.components().next_back()) else {
            break;
        };
        rest.push(name);
        there = parent;
    }
    let base = if there.as_os_str().is_empty() {
        Path::new(".")
    } else {
        there
    };
    let mut out = base.canonicalize().map_err(io(path))?;
    for c in rest.into_iter().rev() {
        match c {
            Component::ParentDir => drop(out.pop()),
            Component::Normal(name) => out.push(name),
            _ => {}
        }
    }
    Ok(out)
}

/// A name beside `path` for a file being written there, unique to this
/// process and this call: two threads writing one file each write their
/// own, and the rename of a whole file is the last step.
pub(crate) fn beside(path: &Path) -> PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{n}.para-tmp", std::process::id()));
    PathBuf::from(tmp)
}

/// Write `bytes` to `path` whole, unless a file is there: a name made from
/// its content (a hash), whose file holds these bytes already.
pub(crate) fn write_once(path: &Path, bytes: &[u8]) -> Result<()> {
    if path.is_file() {
        return Ok(());
    }
    let tmp = beside(path);
    fs::write(&tmp, bytes).map_err(io(&tmp))?;
    fs::rename(&tmp, path).map_err(io(path))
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
