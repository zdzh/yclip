use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::resolve::RESERVED;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub commands: Vec<CommandEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandEntry {
    pub alias: String,
    pub command: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ScopeSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ScopeSpec {
    One(String),
    Many(Vec<String>),
}

impl ScopeSpec {
    pub fn patterns(&self) -> Vec<&str> {
        match self {
            ScopeSpec::One(s) => vec![s.as_str()],
            ScopeSpec::Many(v) => v.iter().map(String::as_str).collect(),
        }
    }

    pub fn from_patterns(patterns: Vec<String>) -> Option<Self> {
        match patterns.len() {
            0 => None,
            1 => Some(ScopeSpec::One(patterns.into_iter().next().unwrap())),
            _ => Some(ScopeSpec::Many(patterns)),
        }
    }
}

/// `~/.config/yclip/config.toml`, overridable with `YCLIP_CONFIG`.
pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("YCLIP_CONFIG") {
        let p = PathBuf::from(p);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("yclip")
        .join("config.toml")
}

/// A missing file is an empty config, not an error. A malformed file is fatal.
pub fn load(path: &Path) -> Result<Config> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let cfg: Config = toml::from_str(&text)
                .with_context(|| format!("{}: invalid config", path.display()))?;
            validate(&cfg).with_context(|| format!("{}", path.display()))?;
            Ok(cfg)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

pub fn save(path: &Path, cfg: &Config) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let text = toml::to_string_pretty(cfg)?;
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

pub fn validate(cfg: &Config) -> Result<()> {
    let mut seen: Vec<(String, Vec<String>)> = Vec::new();
    for (i, e) in cfg.commands.iter().enumerate() {
        let n = i + 1;
        if e.alias.trim().is_empty() {
            bail!("command #{n}: alias must not be empty");
        }
        if e.alias.chars().any(char::is_whitespace) {
            bail!("command #{n} (`{}`): alias must not contain whitespace", e.alias);
        }
        if e.alias.starts_with('-') {
            bail!("command #{n} (`{}`): alias must not start with `-`", e.alias);
        }
        if RESERVED.contains(&e.alias.as_str()) {
            bail!(
                "command #{n}: `{}` is a reserved subcommand name and cannot be an alias",
                e.alias
            );
        }
        if e.description.trim().is_empty() {
            bail!("command #{n} (`{}`): description must not be empty", e.alias);
        }
        if e.command.trim().is_empty() {
            bail!("command #{n} (`{}`): command must not be empty", e.alias);
        }
        let mut scopes: Vec<String> = match &e.scope {
            Some(s) => s
                .patterns()
                .iter()
                .map(|p| {
                    if !p.starts_with('/') && !p.starts_with('~') {
                        return Err(anyhow::anyhow!(
                            "command #{n} (`{}`): scope `{p}` must be an absolute path or start with `~`",
                            e.alias
                        ));
                    }
                    Ok((*p).to_string())
                })
                .collect::<Result<Vec<_>>>()?,
            None => Vec::new(),
        };
        scopes.sort();
        if seen.iter().any(|(a, s)| *a == e.alias && *s == scopes) {
            bail!(
                "command #{n}: duplicate alias `{}` with the same scope",
                e.alias
            );
        }
        seen.push((e.alias.clone(), scopes));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(alias: &str, scope: Option<ScopeSpec>) -> CommandEntry {
        CommandEntry {
            alias: alias.into(),
            command: "./run.sh".into(),
            description: "does a thing".into(),
            scope,
        }
    }

    #[test]
    fn scope_spec_accepts_a_string_or_an_array() {
        let cfg: Config = toml::from_str(
            r#"
            [[commands]]
            alias = "one"
            command = "x"
            description = "d"
            scope = "~/a"

            [[commands]]
            alias = "many"
            command = "x"
            description = "d"
            scope = ["~/a", "~/b"]
            "#,
        )
        .unwrap();
        assert_eq!(cfg.commands[0].scope, Some(ScopeSpec::One("~/a".into())));
        assert_eq!(
            cfg.commands[1].scope,
            Some(ScopeSpec::Many(vec!["~/a".into(), "~/b".into()]))
        );
    }

    #[test]
    fn duplicate_alias_in_the_same_scope_is_rejected() {
        let cfg = Config {
            commands: vec![
                entry("deploy", None),
                entry("deploy", None),
            ],
        };
        assert!(validate(&cfg).is_err());
    }

    #[test]
    fn duplicate_alias_in_different_scopes_is_allowed() {
        let cfg = Config {
            commands: vec![
                entry("deploy", Some(ScopeSpec::One("~/a".into()))),
                entry("deploy", Some(ScopeSpec::One("~/b".into()))),
            ],
        };
        assert!(validate(&cfg).is_ok());
    }

    #[test]
    fn reserved_subcommand_names_cannot_be_aliases() {
        let cfg = Config {
            commands: vec![entry("list", None)],
        };
        let err = validate(&cfg).unwrap_err().to_string();
        assert!(err.contains("reserved"), "{err}");
    }

    #[test]
    fn relative_scopes_are_rejected() {
        let cfg = Config {
            commands: vec![entry("deploy", Some(ScopeSpec::One("work/*".into())))],
        };
        assert!(validate(&cfg).is_err());
    }

    #[test]
    fn missing_file_is_an_empty_config() {
        let cfg = load(Path::new("/nonexistent/yclip/config.toml")).unwrap();
        assert!(cfg.commands.is_empty());
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = std::env::temp_dir().join(format!("yclip-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let cfg = Config {
            commands: vec![entry("deploy", Some(ScopeSpec::One("~/work/*".into())))],
        };
        save(&path, &cfg).unwrap();
        assert_eq!(load(&path).unwrap(), cfg);
        let _ = fs::remove_dir_all(&dir);
    }
}
