use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::{ArgAction, Parser};
use pathdiff::diff_paths;
use walkdir::WalkDir;

#[derive(Parser, Debug)]
#[command(
    version,
    about = "Collect file paths and contents (Rust port of filecollector.py)",
    disable_help_subcommand = true
)]
pub struct Cli {
    #[arg(
        long = "root-dirs",
        value_name = "DIR",
        num_args = 1..,
        default_value = ".",
        help = "Root directories to start from (space-separated)"
    )]
    pub root_dirs: Vec<PathBuf>,

    #[arg(
        long,
        default_value = "file_paths_and_contents.txt",
        help = "Output file, use '-' for stdout"
    )]
    pub output: String,

    #[arg(
        long,
        default_value = ".rs,.toml",
        help = "Comma-separated file extensions to include"
    )]
    pub extensions: String,

    #[arg(
        long = "exclude-dirs",
        default_value = "target",
        help = "Comma-separated directory names to exclude"
    )]
    pub exclude_dirs: String,

    #[arg(long = "only-changed", action = ArgAction::SetTrue, help = "Collect only files changed since last run")]
    pub only_changed: bool,

    #[arg(long = "dry-run", action = ArgAction::SetTrue, help = "Print the list of files that would be collected")]
    pub dry_run: bool,

    #[arg(long = "exclude-rust-tests", action = ArgAction::SetTrue, help = "Exclude content after #[cfg(test)] in Rust files")]
    pub exclude_rust_tests: bool,
}

pub fn run(cli: Cli) -> Result<()> {
    let current_dir = std::env::current_dir().context("failed to get current working directory")?;

    let extensions: Vec<String> = cli
        .extensions
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let excluded_dirs: HashSet<String> = cli
        .exclude_dirs
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let output_is_stdout = cli.output.trim() == "-";
    let output_path: Option<PathBuf> = if output_is_stdout {
        None
    } else {
        Some(current_dir.join(&cli.output))
    };

    let mut files_with_mtime: Vec<(String, f64, PathBuf)> = Vec::new();

    // If only-changed, collect changed paths via git. If git is unavailable or not a repo,
    // we warn and fall back to collecting all files.
    let changed_abs_paths: Option<HashSet<PathBuf>> = if cli.only_changed {
        match collect_git_changed_absolute_paths(&current_dir) {
            Ok(set) => Some(set),
            Err(err) => {
                eprintln!(
                    "Warning: could not determine changed files via git: {}. Falling back to all files.",
                    err
                );
                None
            }
        }
    } else {
        None
    };

    for root_dir in &cli.root_dirs {
        if !root_dir.exists() {
            eprintln!(
                "Warning: Root directory '{}' does not exist, skipping...",
                root_dir.display()
            );
            continue;
        }

        let root_abs = absolutize(&current_dir, root_dir);

        // Determine a basename prefix similar to Python's os.path.basename
        let root_dir_arg_str = root_dir.as_os_str();
        let root_prefix = Path::new(&root_dir_arg_str)
            .file_name()
            .unwrap_or(root_dir_arg_str)
            .to_string_lossy()
            .to_string();

        let walker = WalkDir::new(&root_abs).into_iter().filter_entry(|e| {
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy().to_string();
                return !excluded_dirs.contains(&name);
            }
            true
        });

        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(err) => {
                    eprintln!("Warning: failed to read directory entry: {}", err);
                    continue;
                }
            };

            if !entry.file_type().is_file() {
                continue;
            }

            let file_name = entry.file_name().to_string_lossy();
            if !ends_with_any(&file_name, &extensions) {
                continue;
            }

            let abs_path = absolutize(&current_dir, entry.path());

            // Exclude output file (if output is a file)
            if let Some(out) = &output_path {
                if same_path(&abs_path, out) {
                    continue;
                }
            }

            // If only-changed, require presence in git-changed set
            if let Some(changed) = &changed_abs_paths {
                // Use canonicalized paths for robust comparison
                let abs_norm = abs_path.canonicalize().unwrap_or(abs_path.clone());
                if !changed.contains(&abs_norm) {
                    continue;
                }
            }

            let rel = diff_paths(&abs_path, &root_abs).unwrap_or_else(|| abs_path.clone());
            let rel_str = normalize_to_forward_slashes(&rel);
            let prefixed = format!("{}/{}", root_prefix, rel_str);

            files_with_mtime.push((prefixed, 0.0, abs_path));
        }
    }

    let mut changed_files: Vec<(String, PathBuf)> = files_with_mtime
        .iter()
        .map(|(rel, _mtime, path)| (rel.clone(), path.clone()))
        .collect();

    // Ensure deterministic output ordering
    changed_files.sort_by(|a, b| a.0.cmp(&b.0));

    if cli.dry_run {
        for (rel, _) in &changed_files {
            println!("{}", rel);
        }
    } else {
        if output_is_stdout {
            let stdout = std::io::stdout();
            let mut handle = stdout.lock();
            for (rel, path) in &changed_files {
                let formatted = read_and_format(path, rel, cli.exclude_rust_tests);
                handle.write_all(formatted.as_bytes())?;
            }
        } else {
            let out_path = output_path.expect("output path expected");
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).ok();
            }
            let mut file = fs::File::create(&out_path).with_context(|| {
                format!("failed to create output file '{}':", out_path.display())
            })?;
            for (rel, path) in &changed_files {
                let formatted = read_and_format(path, rel, cli.exclude_rust_tests);
                file.write_all(formatted.as_bytes())?;
            }
        }
    }

    Ok(())
}

fn ends_with_any<S: AsRef<str>>(name: &str, exts: &[S]) -> bool {
    exts.iter().any(|ext| name.ends_with(ext.as_ref()))
}

fn absolutize(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    // Try to normalize both paths; fall back to string compare of absolute-style paths
    let na = a.canonicalize().unwrap_or_else(|_| a.to_path_buf());
    let nb = b.canonicalize().unwrap_or_else(|_| b.to_path_buf());
    na == nb
}

fn normalize_to_forward_slashes(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    s.replace('\\', "/")
}

fn format_file(relative_path: &str, content: &str) -> String {
    format!(
        "File: {relative_path}\nContent:\n{content}\n{sep}\n\n",
        sep = "=".repeat(50)
    )
}

fn read_and_format(file_path: &Path, relative_path: &str, exclude_rust_tests: bool) -> String {
    match fs::read_to_string(file_path) {
        Ok(mut content) => {
            if exclude_rust_tests && file_path.extension() == Some(OsStr::new("rs")) {
                content = filter_rust_test_content(&content);
            }
            format_file(relative_path, &content)
        }
        Err(e) => format!(
            "File: {relative_path}\nError reading file: {e}\n{sep}\n\n",
            sep = "=".repeat(50)
        ),
    }
}

fn filter_rust_test_content(content: &str) -> String {
    let mut filtered = Vec::with_capacity(content.len());
    let mut in_test_section = false;
    let mut brace_count: i32 = 0;

    for line in content.lines() {
        let stripped = line.trim_start();
        if stripped.starts_with("#[cfg(test)]") {
            in_test_section = true;
            // do not push this line
        }

        if in_test_section {
            let open_braces = count_char(line, '{') as i32;
            let close_braces = count_char(line, '}') as i32;
            brace_count += open_braces - close_braces;

            if brace_count <= 0 && (open_braces > 0 || brace_count < 0) {
                in_test_section = false;
                brace_count = 0;
            }
            continue; // skip lines within test section
        }

        filtered.push(line);
    }

    filtered.join("\n")
}

fn count_char(s: &str, ch: char) -> usize {
    s.chars().filter(|c| *c == ch).count()
}

fn collect_git_changed_absolute_paths(cwd: &Path) -> Result<HashSet<PathBuf>> {
    use std::process::Command;

    // Determine repository root
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        .context("failed to run 'git rev-parse --show-toplevel'")?;
    if !output.status.success() {
        anyhow::bail!("not a git repository or git not available");
    }
    let repo_root_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let repo_root = PathBuf::from(repo_root_str);

    let mut rel_paths: HashSet<String> = HashSet::new();

    // Unstaged changes vs index
    for args in [
        vec!["diff", "--name-only"],
        // Staged changes vs HEAD
        vec!["diff", "--name-only", "--cached"],
        // Untracked files
        vec!["ls-files", "--others", "--exclude-standard"],
    ] {
        let out = Command::new("git").args(&args).current_dir(cwd).output();
        if let Ok(out) = out {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let p = line.trim();
                    if !p.is_empty() {
                        rel_paths.insert(p.to_string());
                    }
                }
            }
        }
    }

    let mut abs: HashSet<PathBuf> = HashSet::with_capacity(rel_paths.len());
    for rel in rel_paths {
        let joined = repo_root.join(rel);
        let can = joined.canonicalize().unwrap_or(joined);
        abs.insert(can);
    }
    Ok(abs)
}
