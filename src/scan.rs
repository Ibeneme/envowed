//! Finds the names of environment variables in source code.

/// Text that comes right before a name, as in `process.env.NAME`.
const DOTTED: &[&str] = &["process.env.", "import.meta.env.", "Bun.env."];

/// Text that comes right before a quoted name, as in `getenv("NAME")`.
const QUOTED: &[&str] = &[
    "process.env[",
    "import.meta.env[",
    "Bun.env[",
    "Deno.env.get(",
    "os.environ[",
    "os.environ.get(",
    "getenv(",
    "Getenv(",
    "LookupEnv(",
    "ENV[",
    "ENV.fetch(",
    "env::var(",
    "env::var_os(",
];

/// Set by the runtime, the build tool or the host, so nobody writes them in `.env`.
const BUILT_IN: &[&str] = &[
    "NODE_ENV",
    "PATH",
    "HOME",
    "USER",
    "PWD",
    "SHELL",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LANG",
    "TERM",
    "CI",
    "NEXT_RUNTIME",
    "NO_COLOR",
    "FORCE_COLOR",
];
const VITE_BUILT_IN: &[&str] = &["MODE", "DEV", "PROD", "SSR", "BASE_URL"];

/// Returns each name with the line it is on, in order.
pub fn names(source: &str) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    for marker in DOTTED {
        for (at, _) in source.match_indices(marker) {
            let name = leading_name(&source[at + marker.len()..]);
            let vite = marker.starts_with("import.meta") && VITE_BUILT_IN.contains(&name);
            if !vite {
                found.push((name, at));
            }
        }
    }
    for marker in QUOTED {
        for (at, _) in source.match_indices(marker) {
            // `MY_ENV[` and `forgetenv(` are something else.
            let before = source[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = source[at + marker.len()..].trim_start();
            let Some(quote @ ('"' | '\'' | '`')) = rest.chars().next() else {
                continue;
            };
            let name = leading_name(&rest[1..]);
            // `getenv("APP_" + x)` closes the quote too, so also skip a trailing underscore.
            if rest[1 + name.len()..].starts_with(quote) && !name.ends_with('_') {
                found.push((name, at));
            }
        }
    }
    destructured(source, &mut found);

    found.retain(|(name, _)| !name.is_empty() && !BUILT_IN.contains(name));
    found.sort_by_key(|(_, at)| *at);
    let mut line = 1;
    let mut last = 0;
    found
        .into_iter()
        .map(|(name, at)| {
            line += source[last..at].matches('\n').count();
            last = at;
            (name.to_string(), line)
        })
        .collect()
}

/// `const { API_KEY, PORT: port = 3000 } = process.env`
fn destructured<'a>(source: &'a str, found: &mut Vec<(&'a str, usize)>) {
    for marker in ["process.env", "import.meta.env"] {
        for (at, _) in source.match_indices(marker) {
            let after = source[at + marker.len()..].chars().next();
            if after.is_some_and(|c| c == '.' || c == '[' || c.is_alphanumeric() || c == '_') {
                continue;
            }
            let before = source[..at].trim_end();
            let Some(before) = before.strip_suffix('=').map(str::trim_end) else {
                continue;
            };
            let Some(body) = before.strip_suffix('}') else {
                continue;
            };
            let Some(open) = body.rfind('{') else {
                continue;
            };
            let mut start = open + 1;
            for part in body[start..].split(',') {
                let indent = part.len() - part.trim_start().len();
                if !part.trim_start().starts_with("...") {
                    found.push((leading_name(part.trim_start()), start + indent));
                }
                start += part.len() + 1;
            }
        }
    }
}

/// Environment variables are upper case by convention, which also keeps
/// method calls such as `process.env.hasOwnProperty` out.
fn leading_name(text: &str) -> &str {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let end = text.find(|c| !is_name(c)).unwrap_or(text.len());
    let name = &text[..end];
    let valid = name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
        && name.len() > 1
        && !name.contains(|c: char| c.is_ascii_lowercase());
    if valid {
        name
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str) -> Vec<String> {
        names(source).into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn reads_common_languages() {
        for source in [
            "process.env.API_KEY",
            "process.env['API_KEY']",
            "import.meta.env.API_KEY",
            "Deno.env.get(\"API_KEY\")",
            "os.environ[\"API_KEY\"]",
            "os.environ.get( 'API_KEY', 'x')",
            "os.getenv(\"API_KEY\")",
            "os.Getenv(\"API_KEY\")",
            "System.getenv(\"API_KEY\")",
            "ENV.fetch('API_KEY')",
            "std::env::var(\"API_KEY\")",
        ] {
            assert_eq!(found(source), ["API_KEY"], "{source}");
        }
    }

    #[test]
    fn reads_destructuring() {
        let source = "const {\n  API_KEY,\n  PORT: port = 3000,\n  ...rest\n} = process.env;";
        assert_eq!(names(source), [("API_KEY".into(), 2), ("PORT".into(), 3)]);
    }

    #[test]
    fn ignores_what_is_not_a_variable() {
        for source in [
            "process.env.NODE_ENV",
            "import.meta.env.MODE",
            "process.env.hasOwnProperty('x')",
            "process.env[name]",
            "MY_ENV['THING']",
            "getenv(\"APP_\" + name)",
            "f({ API_KEY: 1 }); run(process.env)",
        ] {
            assert!(found(source).is_empty(), "{source}");
        }
        assert_eq!(found("process.env.MODE"), ["MODE"]);
    }

    #[test]
    fn survives_text_that_is_not_ascii() {
        assert_eq!(found("// héllo → process.env.API_KEY é"), ["API_KEY"]);
        assert!(found("getenv(“API_KEY”)").is_empty());
    }
}
