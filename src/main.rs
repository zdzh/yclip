use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

use yclip::config::{self, CommandEntry, Config, ScopeSpec};
use yclip::picker::{self, Outcome};
use yclip::resolve::{self, ResolveError};
use yclip::scope::scope_matches;
use yclip::shell::{self, Shell};
use yclip::tui;

#[derive(Parser)]
#[command(name = "yclip", version, about = "Save shell scripts under short names and run them")]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,

    /// Print the command instead of running it
    #[arg(long, short)]
    print: bool,

    /// Show every command in the picker, not just the in-scope ones
    #[arg(long, short)]
    all: bool,

    /// <alias> [args...]
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Save a new command
    Add {
        alias: String,
        command: String,
        #[arg(long)]
        desc: String,
        /// Restrict the command to a directory pattern; repeatable
        #[arg(long = "scope")]
        scope: Vec<String>,
        /// Overwrite an existing alias
        #[arg(long)]
        force: bool,
    },
    /// Change a saved command
    Edit {
        alias: String,
        #[arg(long)]
        command: Option<String>,
        #[arg(long)]
        desc: Option<String>,
        /// Replace the scope pattern(s)
        #[arg(long = "scope")]
        scope: Vec<String>,
        /// Remove the scope, making the command global
        #[arg(long)]
        clear_scope: bool,
    },
    /// Delete a saved command
    Rm { alias: String },
    /// List commands (only the ones in scope here, unless --all)
    List {
        #[arg(long, short)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Open the interactive picker
    Pick {
        #[arg(long, short)]
        all: bool,
    },
    /// Print the shell integration snippet
    Init { shell: Option<String> },
    #[command(name = "__eval", hide = true)]
    Eval {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(name = "__complete", hide = true)]
    Complete,
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => std::process::ExitCode::from(code),
        Err(e) => {
            eprintln!("yclip: {e:#}");
            std::process::ExitCode::from(1)
        }
    }
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn load() -> Result<Config> {
    config::load(&config::config_path())
}

fn in_scope(entry: &CommandEntry, cwd: &Path) -> bool {
    match &entry.scope {
        None => true,
        Some(spec) => spec.patterns().iter().any(|p| scope_matches(p, cwd)),
    }
}

fn explain(alias: &str, err: &ResolveError) -> String {
    match err {
        ResolveError::NotFound => format!("no command with alias `{alias}`"),
        ResolveError::NotInScope(scopes) => format!(
            "`{alias}` is not in scope here; it is scoped to: {}",
            scopes.join(", ")
        ),
        ResolveError::Ambiguous(which) => format!(
            "`{alias}` is ambiguous here; equally specific candidates: {}",
            which.join(", ")
        ),
    }
}

fn run() -> Result<u8> {
    let cli = Cli::parse();
    match cli.command {
        Some(Cmd::Eval { args }) => eval(&args),
        Some(Cmd::Complete) => complete(),
        Some(cmd) => {
            handle(cmd)?;
            Ok(0)
        }
        None if !cli.args.is_empty() => {
            if cli.print {
                print_command(&cli.args)
            } else {
                bail!(
                    "shell integration is not installed. Add `eval \"$(yclip init)\"` to your shell rc, \
                     or use `yclip --print <alias>` to see the command without running it"
                )
            }
        }
        None => pick_and_emit(cli.all),
    }
}

fn print_command(args: &[String]) -> Result<u8> {
    let cfg = load()?;
    match resolve::resolve(&cfg, &args[0], &cwd()) {
        Ok(entry) => {
            println!("{}", shell::command_line(entry, &args[1..]));
            Ok(0)
        }
        Err(e) => {
            eprintln!("yclip: {}", explain(&args[0], &e));
            Ok(1)
        }
    }
}

/// `__eval` is what the shell function calls. It prints shell code for the
/// function to `eval`, or nothing plus a non-zero exit when it cannot.
fn eval(args: &[String]) -> Result<u8> {
    let here = cwd();

    if args.is_empty() || args[0] == "pick" {
        let all = args.iter().skip(1).any(|a| a == "-a" || a == "--all");
        return pick_and_emit(all);
    }

    if args[0] == "--print" || args[0] == "-p" {
        if args.len() < 2 {
            bail!("--print needs an alias");
        }
        let cfg = load()?;
        return match resolve::resolve(&cfg, &args[1], &here) {
            Ok(entry) => {
                let line = shell::command_line(entry, &args[2..]);
                // Whatever `__eval` prints gets `eval`ed, so print via printf.
                println!("printf '%s\\n' {}", shell::quote(&line));
                Ok(0)
            }
            Err(e) => {
                eprintln!("yclip: {}", explain(&args[1], &e));
                Ok(1)
            }
        };
    } else if resolve::RESERVED.contains(&args[0].as_str()) {
        println!("{}", shell::passthrough(args));
        return Ok(0);
    }

    let cfg = load()?;
    match resolve::resolve(&cfg, &args[0], &here) {
        Ok(entry) => {
            println!("{}", shell::command_line(entry, &args[1..]));
            Ok(0)
        }
        Err(e) => {
            eprintln!("yclip: {}", explain(&args[0], &e));
            Ok(1)
        }
    }
}

fn pick_and_emit(all: bool) -> Result<u8> {
    let cfg = load()?;
    let candidates = picker::candidates(&cfg, &cwd());
    match tui::run(candidates, all)? {
        Outcome::Run(c) => {
            println!("{}", shell::command_line_for(&c.command, &[]));
            Ok(0)
        }
        Outcome::Insert(c) => {
            let shell = Shell::current().unwrap_or(Shell::Zsh);
            println!("{}", shell::insert(shell, &shell::command_line_for(&c.command, &[])));
            Ok(0)
        }
        Outcome::Cancel => Ok(1),
    }
}

fn complete() -> Result<u8> {
    let cfg = load().unwrap_or_default();
    let here = cwd();
    let mut out = String::new();
    for sub in ["add", "edit", "rm", "list", "pick", "init"] {
        out.push_str(&format!("{sub}:yclip subcommand\n"));
    }
    for entry in cfg.commands.iter().filter(|e| in_scope(e, &here)) {
        let desc = entry.description.replace(':', " ");
        out.push_str(&format!("{}:{}\n", entry.alias, desc));
    }
    print!("{out}");
    Ok(0)
}

fn handle(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Add {
            alias,
            command,
            desc,
            scope,
            force,
        } => {
            let path = config::config_path();
            let mut cfg = config::load(&path)?;
            if force {
                cfg.commands.retain(|e| e.alias != alias);
            } else if cfg.commands.iter().any(|e| e.alias == alias) {
                bail!(
                    "alias `{alias}` already exists; use `yclip edit {alias} ...` to change it, \
                     or `--force` to replace it"
                );
            }
            cfg.commands.push(CommandEntry {
                alias: alias.clone(),
                command,
                description: desc,
                scope: ScopeSpec::from_patterns(scope),
            });
            config::validate(&cfg)?;
            config::save(&path, &cfg)?;
            println!("added `{alias}`");
            Ok(())
        }
        Cmd::Edit {
            alias,
            command,
            desc,
            scope,
            clear_scope,
        } => {
            let path = config::config_path();
            let mut cfg = config::load(&path)?;
            let touched: Vec<usize> = cfg
                .commands
                .iter()
                .enumerate()
                .filter(|(_, e)| e.alias == alias)
                .map(|(i, _)| i)
                .collect();
            if touched.is_empty() {
                bail!("no command with alias `{alias}`");
            }
            if touched.len() > 1 && (command.is_some() || desc.is_some() || !scope.is_empty() || clear_scope) {
                bail!(
                    "`{alias}` is defined {} times (different scopes); edit the config file directly",
                    touched.len()
                );
            }
            if let Some(c) = command {
                cfg.commands[touched[0]].command = c;
                config::validate(&cfg)?;
                config::save(&path, &cfg)?;
                return Ok(());
            }
            if let Some(d) = desc {
                cfg.commands[touched[0]].description = d;
                config::validate(&cfg)?;
                config::save(&path, &cfg)?;
                return Ok(());
            }
            if clear_scope {
                cfg.commands[touched[0]].scope = None;
                config::validate(&cfg)?;
                config::save(&path, &cfg)?;
                return Ok(());
            }
            if !scope.is_empty() {
                cfg.commands[touched[0]].scope = ScopeSpec::from_patterns(scope);
                config::validate(&cfg)?;
                config::save(&path, &cfg)?;
                return Ok(());
            }
            // no field flags: hand the file to $EDITOR
            let editor = std::env::var("EDITOR")
                .or_else(|_| std::env::var("VISUAL"))
                .unwrap_or_else(|_| "vi".into());
            let status = std::process::Command::new(&editor)
                .arg(&path)
                .status()
                .with_context(|| format!("cannot launch {editor}"))?;
            if !status.success() {
                bail!("{editor} exited with {status}");
            }
            Ok(())
        }
        Cmd::Rm { alias } => {
            let path = config::config_path();
            let mut cfg = config::load(&path)?;
            let before = cfg.commands.len();
            cfg.commands.retain(|e| e.alias != alias);
            if cfg.commands.len() == before {
                bail!("no command with alias `{alias}`");
            }
            config::save(&path, &cfg)?;
            println!("removed `{alias}`");
            Ok(())
        }
        Cmd::List { all, json } => {
            let cfg = load()?;
            let here = cwd();
            let rows: Vec<&CommandEntry> = cfg
                .commands
                .iter()
                .filter(|e| all || in_scope(e, &here))
                .collect();
            if json {
                let items: Vec<serde_json::Value> = rows
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "alias": e.alias,
                            "command": e.command,
                            "description": e.description,
                            "scope": e.scope.as_ref().map(|s| s.patterns()),
                            "in_scope": in_scope(e, &here),
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&items)?);
            } else {
                print_table(&rows, &here);
            }
            Ok(())
        }
        Cmd::Pick { all } => {
            let cfg = load()?;
            let candidates = picker::candidates(&cfg, &cwd());
            match tui::run(candidates, all)? {
                Outcome::Run(c) => {
                    println!("{}", c.command);
                    Ok(())
                }
                Outcome::Insert(c) => {
                    println!("{}", c.command);
                    Ok(())
                }
                Outcome::Cancel => Ok(()),
            }
        }
        Cmd::Init { shell } => {
            let shell = match shell {
                Some(s) => Shell::parse(&s).with_context(|| {
                    format!("unsupported shell `{s}`; expected zsh, bash or fish")
                })?,
                None => Shell::current().with_context(|| {
                    "cannot tell which shell you use; pass it explicitly: `yclip init zsh`"
                })?,
            };
            print!("{}", shell::init(shell));
            Ok(())
        }
        Cmd::Eval { .. } | Cmd::Complete => unreachable!("handled earlier"),
    }
}

fn print_table(rows: &[&CommandEntry], here: &Path) {
    let tty = std::io::stdout().is_terminal();
    let header = ["ALIAS", "DESCRIPTION", "SCOPE", "IN SCOPE"];
    let cells: Vec<[String; 4]> = rows
        .iter()
        .map(|e| {
            [
                e.alias.clone(),
                e.description.clone(),
                e.scope
                    .as_ref()
                    .map(|s| s.patterns().join(", "))
                    .unwrap_or_else(|| "-".into()),
                if in_scope(e, here) { "yes" } else { "no" }.into(),
            ]
        })
        .collect();
    let mut widths = header.map(|h| h.len());
    for row in &cells {
        for (i, c) in row.iter().enumerate() {
            widths[i] = widths[i].max(c.chars().count());
        }
    }
    let mut out = std::io::stdout().lock();
    if tty {
        let line = |cols: [&str; 4]| {
            format!(
                "{:<w0$}  {:<w1$}  {:<w2$}  {:<w3$}",
                cols[0],
                cols[1],
                cols[2],
                cols[3],
                w0 = widths[0],
                w1 = widths[1],
                w2 = widths[2],
                w3 = widths[3]
            )
        };
        let _ = writeln!(out, "{}", line(header));
        let _ = writeln!(
            out,
            "{}",
            line([
                &"-".repeat(widths[0]),
                &"-".repeat(widths[1]),
                &"-".repeat(widths[2]),
                &"-".repeat(widths[3])
            ])
        );
        for row in &cells {
            let _ = writeln!(out, "{}", line([&row[0], &row[1], &row[2], &row[3]]));
        }
    } else {
        let _ = writeln!(out, "{}", header.join("\t"));
        for row in &cells {
            let _ = writeln!(out, "{}", row.join("\t"));
        }
    }
}
