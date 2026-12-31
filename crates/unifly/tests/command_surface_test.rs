//! Checks on the command line as a whole: what the documentation tells
//! people to type parses, and a request file never silently outranks a flag.

use std::fs;
use std::path::{Path, PathBuf};

use clap::error::ErrorKind;
use clap::{Arg, Command, CommandFactory, Parser};
use unifly::cli::args::Cli;

/// Flags that make sense beside `--from-file`: they say how to run the
/// request, not what is in it.
const BESIDE_A_FILE: &[&str] = &["dry_run", "after_system", "allow_secret_removal"];

fn takes_a_file(command: &Command) -> Option<&Arg> {
    command
        .get_arguments()
        .find(|arg| arg.get_id() == "from_file")
}

fn flags_a_file_would_hide(command: &Command, path: &str, found: &mut Vec<String>) {
    if let Some(file) = takes_a_file(command) {
        let declared = |a: &Arg, b: &Arg| {
            command
                .get_arg_conflicts_with(a)
                .iter()
                .any(|other| other.get_id() == b.get_id())
        };
        for arg in command.get_arguments() {
            let id = arg.get_id().as_str();
            if arg.is_positional()
                || arg.is_global_set()
                || matches!(id, "from_file" | "help" | "version")
                || BESIDE_A_FILE.contains(&id)
                || declared(file, arg)
                || declared(arg, file)
            {
                continue;
            }
            found.push(format!("{path} --{}", arg.get_long().unwrap_or(id)));
        }
    }
    for sub in command.get_subcommands() {
        flags_a_file_would_hide(sub, &format!("{path} {}", sub.get_name()), found);
    }
}

#[test]
fn a_request_file_refuses_the_flags_it_would_ignore() {
    let mut command = Cli::command();
    command.build();
    let mut found = Vec::new();
    flags_a_file_would_hide(&command, "unifly", &mut found);
    assert!(
        found.is_empty(),
        "these flags are dropped without a word beside --from-file:\n{}",
        found.join("\n")
    );
}

/// Every Markdown file that shows people or agents how to run unifly.
/// Absent from a packaged crate, which carries only its own directory.
fn guides() -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                found.push(path);
            }
        }
    }
    let krate = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = krate.join("../..");
    let mut found = Vec::new();
    for dir in ["docs/content", "skills", "agents", "commands"] {
        walk(&root.join(dir), &mut found);
    }
    walk(&krate.join("skill"), &mut found);
    for file in ["README.md", "CONTRIBUTING.md"] {
        found.push(root.join(file));
    }
    found.retain(|path| path.is_file());
    found.sort();
    found
}

/// The shell lines of every fenced block in `text`, with their line
/// numbers and continuation lines joined.
fn shell_lines(text: &str) -> Vec<(usize, String)> {
    let mut lines = Vec::new();
    let mut fence: Option<bool> = None;
    let mut pending: Option<(usize, String)> = None;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if let Some(info) = trimmed.strip_prefix("```") {
            fence = match fence {
                Some(_) => None,
                None => Some(matches!(
                    info.trim(),
                    "" | "bash" | "sh" | "zsh" | "console" | "fish"
                )),
            };
            continue;
        }
        if fence != Some(true) {
            continue;
        }
        let (start, mut joined) = pending.take().unwrap_or((index + 1, String::new()));
        if let Some(head) = trimmed.strip_suffix('\\') {
            joined.push_str(head);
            pending = Some((start, joined));
        } else {
            joined.push_str(trimmed);
            lines.push((start, joined));
        }
    }
    lines
}

/// Split a shell line into the argument lists of the commands on it. Covers
/// what the guides use: quotes, comments, pipes, lists, redirects, and
/// command substitution.
fn commands(line: &str) -> Vec<Vec<String>> {
    let mut all = vec![Vec::new()];
    let mut word: Option<String> = None;
    let mut chars = line.chars().peekable();
    let end_word = |word: &mut Option<String>, all: &mut Vec<Vec<String>>| {
        if let (Some(word), Some(last)) = (word.take(), all.last_mut()) {
            last.push(word);
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                let text = word.get_or_insert_default();
                for inner in chars.by_ref().take_while(|inner| *inner != c) {
                    text.push(inner);
                }
            }
            '#' if word.is_none() => break,
            '|' | ';' | '&' | '(' | ')' | '`' => {
                end_word(&mut word, &mut all);
                all.push(Vec::new());
            }
            '>' if word.is_none() || word.as_deref().is_some_and(|w| w == "2") => {
                // A redirect: what follows names a file, not an argument.
                word = None;
                all.push(Vec::new());
            }
            c if c.is_whitespace() => end_word(&mut word, &mut all),
            c => word.get_or_insert_default().push(c),
        }
    }
    end_word(&mut word, &mut all);
    all
}

/// The arguments of a `unifly` run, past any `VAR=value` in front of it.
fn unifly_args(words: &[String]) -> Option<&[String]> {
    let at = words
        .iter()
        .position(|word| !word.contains('=') && word != "$" && word != "sudo")?;
    (words[at] == "unifly").then(|| &words[at..])
}

#[test]
fn every_documented_command_parses() {
    let mut checked = 0;
    let mut broken = Vec::new();
    for guide in guides() {
        let text = fs::read_to_string(&guide).expect("guide is readable");
        for (number, line) in shell_lines(&text) {
            for words in commands(&line) {
                let Some(args) = unifly_args(&words) else {
                    continue;
                };
                if !cfg!(feature = "tui") && args.iter().any(|arg| arg == "tui") {
                    continue;
                }
                checked += 1;
                let Err(error) = Cli::try_parse_from(args) else {
                    continue;
                };
                // `<ID>` and `$VAR` stand in for a value the reader supplies.
                let stands_in = args.iter().any(|arg| arg.contains(['<', '$']));
                let accepted = match error.kind() {
                    ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => true,
                    ErrorKind::InvalidValue | ErrorKind::ValueValidation => stands_in,
                    _ => false,
                };
                if !accepted {
                    let reason = error.to_string();
                    broken.push(format!(
                        "{}:{number}: {line}\n    {}",
                        guide.display(),
                        reason.lines().next().unwrap_or_default()
                    ));
                }
            }
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
    assert!(checked > 0, "no commands found in the guides");
}
