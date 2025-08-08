# filecollector (Rust)

A robust Rust CLI that mirrors and improves `filecollector.py`.
It collects files from one or more root directories, filtering by extensions,
excluding directories, optionally restricting to Git-changed files, and optionally
stripping Rust `#[cfg(test)]` sections from `.rs` files when writing content.

## Highlights
- Idiomatic Rust CLI using `clap`
- No local state files: `--only-changed` is Git-aware (staged, unstaged, untracked)
- Fast traversal with `walkdir` and directory pruning
- Deterministic output ordering
- Windows-friendly path handling (forward slashes in output)
- Short alias binary: `filec`

## Install

From the repo root:

```
cd filecollector
cargo build --release
```

Binaries will be at `target/release/`. To install into your Cargo bin (adds to PATH):
```
cargo install --path filecollector
```

Binaries: `target/release/filecollector` and `target/release/filec` (`.exe` on Windows).

To install into your Cargo bin (makes `filecollector` and `filec` available on PATH):
```
cargo install --path filecollector
```

## Usage

```
filecollector --help
filec --help
```

Key options:
- `--root-dirs <DIR> ...`: One or more roots to traverse. Default: `.`
- `--output <PATH>`: Output file path, or `-` for stdout. Default: `file_paths_and_contents.txt`
- `--extensions <CSV>`: Comma-separated file extensions to include. Default: `.rs,.toml`
- `--exclude-dirs <CSV>`: Comma-separated directory names to exclude. Default: `target`
- `--only-changed`: Restrict to files changed in Git (staged, unstaged, untracked)
- `--dry-run`: Print only the list of matching relative paths
- `--exclude-rust-tests`: Strip content gated by `#[cfg(test)]` from Rust files

## Examples

- Collect Rust and TOML files from current directory and write to default output file:
```
filecollector
```

- Collect from multiple roots, exclude `node_modules` and `target`, write to stdout:
```
filecollector --root-dirs . ..\\other --exclude-dirs target,node_modules --output -
```

- Only include files changed in your Git working tree:
```
filecollector --only-changed
```

- Dry run (print matching relative paths only):
```
filecollector --dry-run
```

- Collect `.rs,.toml,.md` and strip Rust test sections:
```
filecollector --extensions .rs,.toml,.md --exclude-rust-tests
```

## Output format
Each file is emitted in this format:
```
File: <prefixed-relative-path>
Content:
<file contents>
==================================================

```
The relative path is normalized to use forward slashes and is prefixed with the basename of the root directory to avoid conflicts across multiple roots.

## Notes on Git detection
When `--only-changed` is used, the tool queries Git for:
- Unstaged: `git diff --name-only`
- Staged: `git diff --name-only --cached`
- Untracked: `git ls-files --others --exclude-standard`

If Git is unavailable or not a repo, it falls back to including all files and prints a warning.

## License
MIT
