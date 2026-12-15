use std::path::Path;

use crate::config::{CommandEntry, Config};
use crate::scope::{scope_matches, specificity};

/// Subcommand names an **Alias** may not take.
pub const RESERVED: &[&str] = &[
    "add",
    "edit",
    "rm",
    "list",
    "pick",
    "init",
    "completions",
    "help",
    "__eval",
    "__complete",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    NotFound,
    /// The **Alias** exists, but only behind **Scope**s that do not match here.
    NotInScope(Vec<String>),
    /// Two in-scope **Command**s tie for the most specific **Scope**.
    Ambiguous(Vec<String>),
}

fn describe(entry: &CommandEntry) -> String {
    match &entry.scope {
        Some(s) => format!("{} (scope: {})", entry.alias, s.patterns().join(", ")),
        None => format!("{} (global)", entry.alias),
    }
}

/// Resolve an **Alias** to the single in-scope **Command** that wins at `cwd`.
///
/// The most specific **Scope** wins; a **Command** with no **Scope** is the
/// least specific. **Alias** matching is exact — no fuzzy matching here.
pub fn resolve<'a>(
    cfg: &'a Config,
    alias: &str,
    cwd: &Path,
) -> Result<&'a CommandEntry, ResolveError> {
    let mut scored: Vec<(&CommandEntry, (u8, usize))> = Vec::new();
    let mut other_scopes: Vec<String> = Vec::new();

    for entry in cfg.commands.iter().filter(|e| e.alias == alias) {
        match &entry.scope {
            None => scored.push((entry, (0, 0))),
            Some(spec) => {
                let mut best: Option<(u8, usize)> = None;
                for pattern in spec.patterns() {
                    other_scopes.push(pattern.to_string());
                    if scope_matches(pattern, cwd) {
                        let s = specificity(pattern);
                        if best.is_none_or(|b| s > b) {
                            best = Some(s);
                        }
                    }
                }
                if let Some(s) = best {
                    scored.push((entry, s));
                }
            }
        }
    }

    if scored.is_empty() {
        if other_scopes.is_empty() {
            return Err(ResolveError::NotFound);
        }
        other_scopes.sort();
        other_scopes.dedup();
        return Err(ResolveError::NotInScope(other_scopes));
    }

    let max = scored.iter().map(|(_, s)| *s).max().unwrap();
    let winners: Vec<&CommandEntry> = scored
        .iter()
        .filter(|(_, s)| *s == max)
        .map(|(e, _)| *e)
        .collect();
    if winners.len() > 1 {
        return Err(ResolveError::Ambiguous(
            winners.iter().map(|e| describe(e)).collect(),
        ));
    }
    Ok(winners[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ScopeSpec;

    fn cfg(commands: Vec<CommandEntry>) -> Config {
        Config { commands }
    }

    fn entry(alias: &str, scope: Option<ScopeSpec>) -> CommandEntry {
        CommandEntry {
            alias: alias.into(),
            command: format!("run-{alias}"),
            description: "d".into(),
            scope,
        }
    }

    #[test]
    fn resolves_a_global_command_anywhere() {
        let c = cfg(vec![entry("deploy", None)]);
        let got = resolve(&c, "deploy", Path::new("/anywhere")).unwrap();
        assert_eq!(got.command, "run-deploy");
    }

    #[test]
    fn unknown_alias_is_not_found() {
        let c = cfg(vec![entry("deploy", None)]);
        assert_eq!(
            resolve(&c, "nope", Path::new("/x")).unwrap_err(),
            ResolveError::NotFound
        );
    }

    #[test]
    fn scoped_command_is_invisible_outside_its_scope() {
        let c = cfg(vec![entry(
            "deploy",
            Some(ScopeSpec::One("/work/a".into())),
        )]);
        let err = resolve(&c, "deploy", Path::new("/work/b")).unwrap_err();
        assert_eq!(err, ResolveError::NotInScope(vec!["/work/a".into()]));
    }

    #[test]
    fn scoped_command_wins_over_the_global_one() {
        let c = cfg(vec![
            entry("deploy", None),
            entry("deploy", Some(ScopeSpec::One("/work/a".into()))),
        ]);
        let global = resolve(&c, "deploy", Path::new("/other")).unwrap();
        assert_eq!(global.scope, None);
        let scoped = resolve(&c, "deploy", Path::new("/work/a/src")).unwrap();
        assert!(scoped.scope.is_some());
    }

    #[test]
    fn narrower_scope_beats_wider_scope() {
        let c = cfg(vec![
            entry("deploy", Some(ScopeSpec::One("/work/*".into()))),
            entry("deploy", Some(ScopeSpec::One("/work/yclip".into()))),
        ]);
        let got = resolve(&c, "deploy", Path::new("/work/yclip")).unwrap();
        assert_eq!(got.scope, Some(ScopeSpec::One("/work/yclip".into())));
    }

    #[test]
    fn equally_specific_scopes_are_ambiguous() {
        let c = cfg(vec![
            entry("deploy", Some(ScopeSpec::One("/work/a*".into()))),
            entry("deploy", Some(ScopeSpec::One("/work/*b".into()))),
        ]);
        let err = resolve(&c, "deploy", Path::new("/work/ab")).unwrap_err();
        assert!(matches!(err, ResolveError::Ambiguous(_)));
    }

    #[test]
    fn a_more_literal_pattern_beats_a_wildcard_one() {
        let c = cfg(vec![
            entry("deploy", Some(ScopeSpec::One("/work/*".into()))),
            entry("deploy", Some(ScopeSpec::One("/work/a*".into()))),
        ]);
        let got = resolve(&c, "deploy", Path::new("/work/ab")).unwrap();
        assert_eq!(got.scope, Some(ScopeSpec::One("/work/a*".into())));
    }
}
