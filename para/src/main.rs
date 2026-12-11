//! `para`, the command: a thin wrapper of the `parasite` library. The trust
//! record is the command's: the library takes `Trust` as an argument.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use parasite::{Checked, Options, Site, Trust};

const USAGE: &str = "\
usage: para build [DIR] [--sandbox] [-o OUTPUT] [--config FILE]
       para check [DIR] [--all] [--sandbox] [-o OUTPUT] [--config FILE]
       para preview PAGE [DIR] [--sandbox] [-o FILE] [--config FILE]
       para trust [DIR]
       para untrust [DIR]
       para --version

DIR is the site directory (default: the working directory). A site is built
untrusted unless `para trust` recorded it; --sandbox builds it untrusted
whatever the record says. -o writes the pages there instead of the config's
output; --config reads that file instead of the site's parasite.toml. check reads
the HTML files the last build wrote (build first); --all, every HTML file
in the output but the site's static files. preview writes the HTML page of
the source PAGE, as a build would make it, to standard output (-o: to FILE),
building nothing.";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("para: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<ExitCode, String> {
    let mut args = args.into_iter();
    let command = args.next().unwrap_or_default();
    let (mut dir, mut sandbox, mut output, mut config) = (None, false, None, None);
    let (mut all, mut page) = (false, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--sandbox" => sandbox = true,
            "--all" if command == "check" => all = true,
            "-o" | "--output" => output = Some(PathBuf::from(args.next().ok_or("-o: no directory given")?)),
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config: no file given")?)),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            _ if command == "preview" && page.is_none() && !a.starts_with('-') => {
                page = Some(PathBuf::from(a))
            }
            _ if a.starts_with('-') || dir.is_some() => return Err(format!("{a}: unexpected\n{USAGE}")),
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let dir = dir.unwrap_or_else(|| ".".into());
    let open = || {
        let trust = match !sandbox && trusted(&record_path()?, &dir)? {
            true => Trust::Trusted,
            false => Trust::Untrusted,
        };
        let options = Options {
            // (a preview's -o is its page's file)
            output: output.clone().filter(|_| command != "preview"),
            cache: None,
            config: config.clone(),
            ..Options::default()
        };
        let site = Site::open(&dir, trust, options).map_err(|e| e.to_string())?;
        Ok::<_, String>((site, trust))
    };
    match command.as_str() {
        "build" => {
            let (mut site, trust) = open()?;
            let built = site.build();
            for w in site.warnings() {
                eprintln!("para: warning: {w}");
            }
            let s = built.map_err(|e| e.to_string())?;
            let mode = format!("{trust:?}").to_lowercase();
            eprintln!(
                "{mode}: read {}, rendered {}, wrote {}; search wrote {}",
                s.read, s.render, s.write, s.search
            );
        }
        "check" => {
            let site = open()?.0;
            let faults = match all {
                true => site.check_all(),
                false => site.check(),
            };
            let checked = faults.map_err(|e| e.to_string())?;
            for (page, fault) in &checked.faults {
                eprintln!("{page}: {fault}");
            }
            eprintln!("{}", checked_line(&checked));
            if !checked.faults.is_empty() {
                return Ok(ExitCode::FAILURE);
            }
        }
        "preview" => {
            let page = page.ok_or(format!("preview: no page given\n{USAGE}"))?;
            let text = fs::read_to_string(&page).map_err(|e| format!("{}: {e}", page.display()))?;
            let html = open()?
                .0
                .preview(&real(&page)?, &text)
                .map_err(|e| e.to_string())?;
            match &output {
                Some(f) => fs::write(f, html).map_err(|e| format!("{}: {e}", f.display()))?,
                None => {
                    std::io::Write::write_all(&mut std::io::stdout(), &html).map_err(|e| e.to_string())?
                }
            }
        }
        "trust" | "untrust" => record(&record_path()?, &dir, command == "trust")?,
        "-h" | "--help" => println!("{USAGE}"),
        "-V" | "--version" => println!("{}", version()),
        _ => return Err(format!("{command:?}: not a command\n{USAGE}")),
    }
    Ok(ExitCode::SUCCESS)
}

/// What `para check` says last, as `build` says its counts.
fn checked_line(c: &Checked) -> String {
    match c.faults.len() {
        0 => format!("checked {}: every one parses as XML", files(c.files)),
        n => format!("checked {}: {n} with a fault above", files(c.files)),
    }
}

fn files(n: usize) -> String {
    match n {
        1 => "1 HTML file".into(),
        n => format!("{n} HTML files"),
    }
}

/// `para 0.1.0`, and the commit it was built from when the build was told
/// it (`PARA_COMMIT`, which the release workflow sets).
fn version() -> String {
    let v = env!("CARGO_PKG_VERSION");
    match option_env!("PARA_COMMIT").filter(|c| !c.is_empty()) {
        Some(commit) => format!("para {v} ({commit})"),
        None => format!("para {v}"),
    }
}

/// The builder's record of trusted directories, outside any site: one
/// resolved path a line.
fn record_path() -> Result<PathBuf, String> {
    // none found: an error, not a relative path (a site could hold one)
    let dir = dirs::config_dir().ok_or("no config directory on this system for the trust record")?;
    Ok(dir.join("para").join("trusted"))
}

/// Record `dir` as trusted, or not.
fn record(path: &Path, dir: &Path, trust: bool) -> Result<(), String> {
    let dir = real(dir)?;
    let mut dirs = read_record(path)?;
    dirs.retain(|d| *d != dir);
    if trust {
        dirs.push(dir);
    }
    let text: String = dirs.iter().map(|d| format!("{}\n", d.display())).collect();
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(fail)?;
    fs::write(path, text).map_err(fail)
}

fn read_record(path: &Path) -> Result<Vec<PathBuf>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text.lines().map(PathBuf::from).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn trusted(path: &Path, dir: &Path) -> Result<bool, String> {
    Ok(read_record(path)?.contains(&real(dir)?))
}

fn real(dir: &Path) -> Result<PathBuf, String> {
    dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_says_what_it_read() {
        let ok = Checked {
            files: 12,
            faults: vec![],
        };
        assert_eq!(
            checked_line(&ok),
            "checked 12 HTML files: every one parses as XML"
        );
        let bad = Checked {
            files: 1,
            faults: vec![("a.html".into(), "line 1: x".into())],
        };
        assert_eq!(checked_line(&bad), "checked 1 HTML file: 1 with a fault above");
    }

    #[test]
    fn trust_and_untrust() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, site) = (tmp.path().join("para/trusted"), tmp.path().join("site"));
        fs::create_dir(&site).unwrap();
        assert!(!trusted(&path, &site).unwrap());
        record(&path, &site, true).unwrap();
        record(&path, &site.join("."), true).unwrap();
        assert!(trusted(&path, &site).unwrap());
        assert_eq!(read_record(&path).unwrap().len(), 1);
        record(&path, &site, false).unwrap();
        assert!(!trusted(&path, &site).unwrap());
    }
}
