mod scan;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HELP: &str = "\
envowed: finds environment variables your code uses but .env.example never mentions.
It prints names only, never values.

USAGE:
    envowed [OPTIONS] [FOLDER]

OPTIONS:
    -e, --example <FILE>  Example file to compare with [default: .env.example,
                          .env.sample, .env.template or .env.dist]
    -i, --ignore <NAME>   Skip a variable. Can be used more than once
    -w, --write           Add the missing names to the example file, with no values
        --unused          Also fail when the example lists names the code never uses
    -h, --help            Show this help
    -V, --version         Show the version

EXIT CODES:
    0  nothing owed    1  problems found    2  something went wrong
";

const EXAMPLES: &[&str] = &[".env.example", ".env.sample", ".env.template", ".env.dist"];
const EXTENSIONS: &[&str] = &[
    "js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "vue", "svelte", "astro", "py", "rb", "go", "rs",
    "php", "java", "kt",
];
const SKIPPED: &[&str] =
    &["node_modules", "target", "dist", "build", "out", "vendor", "coverage", "venv", "__pycache__"];
const MAX_FILE: u64 = 2 * 1024 * 1024;

#[derive(Default)]
struct Options {
    folder: PathBuf,
    example: Option<PathBuf>,
    ignore: BTreeSet<String>,
    write: bool,
    unused: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("envowed: {error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<bool, String> {
    let mut options = Options { folder: PathBuf::from("."), ..Options::default() };
    let mut folder = None;
    let mut args = std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned());
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "-e" | "--example" => options.example = Some(PathBuf::from(value()?)),
            "-i" | "--ignore" => {
                options.ignore.insert(value()?);
            }
            "-w" | "--write" => options.write = true,
            "--unused" => options.unused = true,
            "-h" | "--help" => return print(HELP).map(|()| true),
            "-V" | "--version" => {
                return print(concat!("envowed ", env!("CARGO_PKG_VERSION"), "\n")).map(|()| true)
            }
            other if other.starts_with('-') => return Err(format!("unknown option '{other}'")),
            path if folder.is_none() => folder = Some(PathBuf::from(path)),
            _ => return Err("give only one folder".into()),
        }
    }
    if let Some(folder) = folder {
        options.folder = folder;
    }
    if !options.folder.is_dir() {
        return Err(format!("{} is not a folder", options.folder.display()));
    }
    check(&options)
}

fn check(options: &Options) -> Result<bool, String> {
    let root = &options.folder;
    let mut used: BTreeMap<String, String> = BTreeMap::new();
    let mut files = Vec::new();
    collect(root, &mut files);
    files.sort();
    for file in &files {
        let Ok(bytes) = fs::read(file) else { continue };
        let source = String::from_utf8_lossy(&bytes);
        for (name, line) in scan::names(&source) {
            if !options.ignore.contains(&name) {
                let shown = file.strip_prefix(root).unwrap_or(file).display();
                used.entry(name).or_insert_with(|| format!("{shown}:{line}"));
            }
        }
    }

    let example = match &options.example {
        Some(path) if path.is_file() || options.write => root_or_given(root, path),
        Some(path) if root.join(path).is_file() => root.join(path),
        Some(path) => return Err(format!("{} does not exist", path.display())),
        None => EXAMPLES
            .iter()
            .map(|name| root.join(name))
            .find(|path| path.is_file())
            .unwrap_or_else(|| root.join(EXAMPLES[0])),
    };
    let example_name = example.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let documented = keys(&example)?;
    let local = keys(&root.join(".env"))?;

    let mut out = String::new();
    let mut failed = false;
    let known = documented.clone().unwrap_or_default();
    let owed: Vec<(&String, &String)> = used.iter().filter(|(name, _)| !known.contains(*name)).collect();
    if !owed.is_empty() {
        let _ = writeln!(out, "Used in code but missing from {example_name}:");
        let width = owed.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
        for (name, place) in &owed {
            let _ = writeln!(out, "  {name:<width$}  {place}");
        }
        if options.write {
            append(&example, &owed)?;
            let _ = writeln!(out, "Added {} to {example_name}.", count(owed.len(), "name"));
        } else {
            failed = true;
        }
    }

    // Only compared when both files exist: a fresh clone has no .env yet.
    if let (Some(documented), Some(local)) = (&documented, &local) {
        let missing: Vec<&String> =
            documented.difference(local).filter(|name| !options.ignore.contains(*name)).collect();
        if !missing.is_empty() {
            let _ = writeln!(out, "In {example_name} but missing from your .env:");
            missing.iter().for_each(|name| {
                let _ = writeln!(out, "  {name}");
            });
            failed = true;
        }
    }

    let unused: Vec<&String> =
        known.iter().filter(|name| !used.contains_key(*name) && !options.ignore.contains(*name)).collect();
    if !unused.is_empty() {
        let _ = writeln!(out, "In {example_name} but not found in the code (may still be needed):");
        unused.iter().for_each(|name| {
            let _ = writeln!(out, "  {name}");
        });
        failed |= options.unused;
    }

    let tracked = tracked_env_files(root);
    if !tracked.is_empty() {
        out.push_str("Tracked by git, so anyone with the repository can read it:\n");
        tracked.iter().for_each(|name| {
            let _ = writeln!(out, "  {name}");
        });
        out.push_str("  Run 'git rm --cached <file>', ignore it, and replace every key inside.\n");
        failed = true;
    }

    if out.is_empty() {
        let _ = writeln!(out, "Nothing owed. {} checked.", count(used.len(), "variable"));
    }
    print(&out)?;
    Ok(!failed)
}

fn root_or_given(root: &Path, path: &Path) -> PathBuf {
    if path.is_file() || path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // `file_type` does not follow links, so loops are impossible.
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
                collect(&path, files);
            }
        } else if kind.is_file()
            && path.extension().is_some_and(|e| EXTENSIONS.contains(&&*e.to_string_lossy()))
            && !name.contains(".min.")
            && entry.metadata().is_ok_and(|m| m.len() <= MAX_FILE)
        {
            files.push(path);
        }
    }
}

/// Reads the names from an env file. Values are dropped straight away.
fn keys(path: &Path) -> Result<Option<BTreeSet<String>>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };
    Ok(Some(parse_keys(&String::from_utf8_lossy(&bytes))))
}

fn parse_keys(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut open_quote: Option<char> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        // Inside a quoted value that spans lines, such as a private key.
        if let Some(quote) = open_quote {
            if line.contains(quote) {
                open_quote = None;
            }
            continue;
        }
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else { continue };
        let name = name.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        names.insert(name.to_string());
        let value = value.trim_start();
        if let Some(quote @ ('"' | '\'' | '`')) = value.chars().next() {
            if !value[1..].contains(quote) {
                open_quote = Some(quote);
            }
        }
    }
    names
}

fn append(path: &Path, owed: &[(&String, &String)]) -> Result<(), String> {
    let mut text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for (name, _) in owed {
        let _ = writeln!(text, "{name}=");
    }
    fs::write(path, text).map_err(|error| format!("could not write {}: {error}", path.display()))
}

/// Env files committed to git, apart from examples. Empty outside a repository.
fn tracked_env_files(root: &Path) -> Vec<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--", ".env", ".env.*", "**/.env", "**/.env.*"])
        .output();
    let Ok(output) = output else { return Vec::new() };
    String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter(|path| !path.is_empty())
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            !["example", "sample", "template", "dist"].iter().any(|word| name.contains(word))
        })
        .map(str::to_string)
        .collect()
}

/// Like `print!`, but piping into `head` ends quietly instead of crashing.
fn print(text: &str) -> Result<(), String> {
    match io::stdout().lock().write_all(text.as_bytes()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_env_files() {
        let text = "\u{feff}# comment\nexport A=1\n B = \"two\"\nKEY=\"-----BEGIN\nNOT_A_KEY=x\nend\"\nC=\nbad name=1\n";
        let names: Vec<String> = parse_keys(text).into_iter().collect();
        assert_eq!(names, ["A", "B", "C", "KEY"]);
    }
}
