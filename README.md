# envowed

**Finds environment variables your code uses but `.env.example` never mentions.**

[![CI](https://github.com/Ibeneme/envowed/actions/workflows/ci.yml/badge.svg)](https://github.com/Ibeneme/envowed/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

```console
$ envowed
Used in code but missing from .env.example:
  DATABASE_URL     src/server.ts:1
  PAYSTACK_SECRET  src/pay.ts:1
In .env.example but not found in the code (may still be needed):
  OLD_API
```

A teammate clones the project, copies `.env.example`, and the app crashes because of a key nobody wrote down. `envowed` reads your code, so it knows which keys are really needed.

- **Never prints values.** Only names are kept or shown.
- **Warns when `.env` is tracked by git**, which would share your keys with everyone who has the repository.
- **Fills in the gaps** with `--write`.
- **Works with** JavaScript, TypeScript, Vue, Svelte, Astro, Python, Ruby, Go, Rust, PHP, Java and Kotlin.

## Install

You need [Rust 1.85 or newer](https://rustup.rs), and git. It is one small program with no other crates.

```sh
cargo install --locked --git https://github.com/Ibeneme/envowed
```

## Usage

```sh
envowed                       # check the current folder
envowed apps/api              # check another one
envowed --write               # add missing names to .env.example
envowed --ignore PORT         # skip a name
envowed --unused              # also fail on names the code never uses
```

### In GitHub Actions

```yaml
- uses: actions/checkout@v7
- run: cargo install --locked --git https://github.com/Ibeneme/envowed
- run: envowed
```

Exit codes: `0` fine, `1` problems found, `2` something went wrong.

## What it checks

| Check | Fails? |
|---|---|
| Used in code, missing from the example file | Yes |
| In the example file, missing from your `.env` (only if you have one) | Yes |
| An env file is tracked by git | Yes |
| In the example file, not found in the code | Only with `--unused` |

## Limits

It looks for common patterns such as `process.env.NAME` and `os.getenv("NAME")`. Names built while the program runs, such as `process.env[prefix + key]`, cannot be found. Names must be upper case. To check the style of `.env` files themselves, use [dotenv-linter](https://github.com/dotenv-linter/dotenv-linter).

## Related tools

- [git-grump](https://github.com/Ibeneme/git-grump) grades your commit messages, and grumbles about the bad ones
- [casetrap](https://github.com/Ibeneme/casetrap) finds file name case mistakes that break on Linux
- [git-stray](https://github.com/Ibeneme/git-stray) finds work that exists only on your computer
- [git-heavy](https://github.com/Ibeneme/git-heavy) finds what makes a repository big
- [localegap](https://github.com/Ibeneme/localegap) finds missing translations
- [mdsnag](https://github.com/Ibeneme/mdsnag) finds broken links in Markdown

## Contributing

Bug reports and pull requests are welcome. Please run this first:

```sh
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

## License

[MIT](LICENSE)
