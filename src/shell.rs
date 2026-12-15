use crate::config::CommandEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Zsh,
    Bash,
    Fish,
}

impl Shell {
    pub const ALL: &'static [Shell] = &[Shell::Zsh, Shell::Bash, Shell::Fish];

    pub fn name(self) -> &'static str {
        match self {
            Shell::Zsh => "zsh",
            Shell::Bash => "bash",
            Shell::Fish => "fish",
        }
    }

    pub fn parse(s: &str) -> Option<Shell> {
        match s.rsplit('/').next().unwrap_or(s).to_ascii_lowercase().as_str() {
            "zsh" => Some(Shell::Zsh),
            "bash" => Some(Shell::Bash),
            "fish" => Some(Shell::Fish),
            _ => None,
        }
    }

    /// `YCLIP_SHELL` (exported by the init snippet) first, then `$SHELL`.
    pub fn current() -> Option<Shell> {
        for var in ["YCLIP_SHELL", "SHELL"] {
            if let Ok(v) = std::env::var(var)
                && let Some(s) = Shell::parse(&v) {
                    return Some(s);
                }
        }
        None
    }
}

/// POSIX single-quote quoting: safe to interpolate into any shell snippet.
pub fn quote(s: &str) -> String {
    if s.is_empty() {
        return "''".into();
    }
    let safe = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c));
    if safe {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The line that `__eval` hands back to the shell for a resolved **Command**.
/// Extra arguments are appended to the end of the **Command** body, quoted.
pub fn command_line(entry: &CommandEntry, args: &[String]) -> String {
    command_line_for(&entry.command, args)
}

pub fn command_line_for(body: &str, args: &[String]) -> String {
    let mut out = body.to_string();
    for a in args {
        out.push(' ');
        out.push_str(&quote(a));
    }
    out
}

/// Subcommand passthrough: `yclip list` inside the shell function turns into
/// `command yclip list`, which `eval` runs.
pub fn passthrough(args: &[String]) -> String {
    let mut out = String::from("command yclip");
    for a in args {
        out.push(' ');
        out.push_str(&quote(a));
    }
    out
}

/// Shell code that puts `command` on the prompt without running it, where the
/// shell supports it. Bash has no prompt buffer, so it lands in history and the
/// user presses Up.
pub fn insert(shell: Shell, command: &str) -> String {
    match shell {
        Shell::Zsh => format!("print -z -- {}", quote(command)),
        Shell::Bash => format!("history -s {}", quote(command)),
        Shell::Fish => format!("printf '%s\\n' {}", quote(command)),
    }
}

pub fn init(shell: Shell) -> String {
    let body = r#"yclip() {
  local __out
  __out="$(command yclip __eval "$@")" || return $?
  eval "$__out"
}"#;
    match shell {
        Shell::Zsh => format!(
            r#"# yclip shell integration (zsh)
export YCLIP_SHELL=zsh

{body}

_yclip_complete() {{
  local -a items
  items=("${{(@f)$(command yclip __complete 2>/dev/null)}}")
  (( ${{#items}} )) || return 1
  _describe -t aliases 'yclip' items
}}

if (( $+functions[compdef] )); then
  compdef _yclip_complete yclip
fi
"#
        ),
        Shell::Bash => format!(
            r#"# yclip shell integration (bash)
export YCLIP_SHELL=bash

{body}

_yclip_complete() {{
  local cur="${{COMP_WORDS[COMP_CWORD]}}"
  local line
  COMPREPLY=()
  while IFS= read -r line; do
    [[ -n $line ]] && COMPREPLY+=("${{line%%:*}}")
  done < <(command yclip __complete 2>/dev/null)
}}
complete -F _yclip_complete yclip
"#
        ),
        Shell::Fish => r#"# yclip shell integration (fish)
set -gx YCLIP_SHELL fish

function yclip --description 'Run a yclip command'
    set -l __out (command yclip __eval $argv)
    set -l __status $status
    if test $__status -ne 0
        return $__status
    end
    eval $__out
end

function __yclip_complete
    command yclip __complete 2>/dev/null
end
complete -c yclip -f -a '(__yclip_complete)'
"#.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> CommandEntry {
        CommandEntry {
            alias: "deploy".into(),
            command: "./scripts/deploy.sh".into(),
            description: "d".into(),
            scope: None,
        }
    }

    #[test]
    fn quote_leaves_plain_words_alone() {
        assert_eq!(quote("prod"), "prod");
        assert_eq!(quote("-d"), "-d");
    }

    #[test]
    fn quote_wraps_and_escapes_unsafe_characters() {
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), "'it'\\''s'");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn args_are_appended_to_the_command_body() {
        let got = command_line(&entry(), &["prod".into(), "two words".into()]);
        assert_eq!(got, "./scripts/deploy.sh prod 'two words'");
    }

    #[test]
    fn no_args_leaves_the_body_untouched() {
        assert_eq!(command_line(&entry(), &[]), "./scripts/deploy.sh");
    }

    #[test]
    fn init_scripts_define_the_function_for_each_shell() {
        for shell in Shell::ALL {
            let snippet = init(*shell);
            assert!(snippet.contains("command yclip __eval"), "{snippet}");
            assert!(snippet.contains(shell.name()), "{snippet}");
        }
    }

    #[test]
    fn shell_parse_accepts_a_path() {
        assert_eq!(Shell::parse("/bin/zsh"), Some(Shell::Zsh));
        assert_eq!(Shell::parse("FISH"), Some(Shell::Fish));
        assert_eq!(Shell::parse("tcsh"), None);
    }
}
