use std::path::Path;

use crate::config::Config;
use crate::scope::scope_matches;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub alias: String,
    pub description: String,
    pub command: String,
    pub in_scope: bool,
    pub scope_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Run(Candidate),
    Insert(Candidate),
    Cancel,
}

pub fn candidates(cfg: &Config, cwd: &Path) -> Vec<Candidate> {
    cfg.commands
        .iter()
        .map(|e| {
            let patterns: Vec<String> = e
                .scope
                .as_ref()
                .map(|s| s.patterns().iter().map(|p| (*p).to_string()).collect())
                .unwrap_or_default();
            let in_scope = patterns.is_empty()
                || patterns.iter().any(|p| scope_matches(p, cwd));
            Candidate {
                alias: e.alias.clone(),
                description: e.description.clone(),
                command: e.command.clone(),
                in_scope,
                scope_label: if patterns.is_empty() {
                    None
                } else {
                    Some(patterns.join(", "))
                },
            }
        })
        .collect()
}

/// The **Picker**'s state machine: no rendering, no terminal, fully testable.
pub struct Picker {
    candidates: Vec<Candidate>,
    pub query: String,
    pub all: bool,
    pub selected: usize,
}

impl Picker {
    pub fn new(candidates: Vec<Candidate>, all: bool) -> Self {
        Picker {
            candidates,
            query: String::new(),
            all,
            selected: 0,
        }
    }

    pub fn total(&self) -> usize {
        self.candidates.len()
    }

    pub fn visible(&self) -> Vec<&Candidate> {
        let q = self.query.to_lowercase();
        self.candidates
            .iter()
            .filter(|c| {
                if !self.all && !c.in_scope {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                c.alias.to_lowercase().contains(&q)
                    || c.description.to_lowercase().contains(&q)
                    || c.command.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn selected_candidate(&self) -> Option<Candidate> {
        self.visible().get(self.selected).map(|c| (*c).clone())
    }

    pub fn insert_char(&mut self, c: char) {
        self.query.push(c);
        self.selected = 0;
    }

    pub fn backspace(&mut self) {
        self.query.pop();
        self.selected = 0;
    }

    pub fn down(&mut self) {
        let n = self.visible().len();
        if n > 0 {
            self.selected = (self.selected + 1) % n;
        }
    }

    pub fn up(&mut self) {
        let n = self.visible().len();
        if n > 0 {
            self.selected = (self.selected + n - 1) % n;
        }
    }

    pub fn toggle_all(&mut self) {
        self.all = !self.all;
        self.selected = 0;
    }

    pub fn accept_run(&self) -> Outcome {
        match self.selected_candidate() {
            Some(c) => Outcome::Run(c),
            None => Outcome::Cancel,
        }
    }

    pub fn accept_insert(&self) -> Outcome {
        match self.selected_candidate() {
            Some(c) => Outcome::Insert(c),
            None => Outcome::Cancel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(alias: &str, in_scope: bool) -> Candidate {
        Candidate {
            alias: alias.into(),
            description: format!("{alias} does things"),
            command: format!("run {alias}"),
            in_scope,
            scope_label: if in_scope { None } else { Some("/work/x".into()) },
        }
    }

    fn picker() -> Picker {
        Picker::new(vec![c("deploy", true), c("docker-up", true), c("other", false)], false)
    }

    #[test]
    fn out_of_scope_candidates_are_hidden_by_default() {
        let p = picker();
        let aliases: Vec<&str> = p.visible().iter().map(|c| c.alias.as_str()).collect();
        assert_eq!(aliases, vec!["deploy", "docker-up"]);
    }

    #[test]
    fn toggling_all_reveals_out_of_scope_candidates() {
        let mut p = picker();
        p.toggle_all();
        assert_eq!(p.visible().len(), 3);
    }

    #[test]
    fn query_filters_on_alias_description_and_command() {
        let mut p = picker();
        p.insert_char('d');
        p.insert_char('o');
        p.insert_char('c');
        assert_eq!(p.visible().len(), 1);
        assert_eq!(p.visible()[0].alias, "docker-up");

        let mut p = picker();
        for ch in "deploy does".chars() {
            p.insert_char(ch);
        }
        assert_eq!(p.visible().len(), 1);
    }

    #[test]
    fn query_is_case_insensitive() {
        let mut p = picker();
        for ch in "DEPLOY".chars() {
            p.insert_char(ch);
        }
        assert_eq!(p.visible().len(), 1);
    }

    #[test]
    fn selection_wraps_around() {
        let mut p = picker();
        assert_eq!(p.selected_candidate().unwrap().alias, "deploy");
        p.down();
        assert_eq!(p.selected_candidate().unwrap().alias, "docker-up");
        p.down();
        assert_eq!(p.selected_candidate().unwrap().alias, "deploy");
        p.up();
        assert_eq!(p.selected_candidate().unwrap().alias, "docker-up");
    }

    #[test]
    fn backspace_restores_the_wider_list() {
        let mut p = picker();
        p.insert_char('z');
        assert!(p.visible().is_empty());
        p.backspace();
        assert_eq!(p.visible().len(), 2);
    }

    #[test]
    fn accepting_with_no_match_cancels() {
        let mut p = picker();
        p.insert_char('z');
        assert_eq!(p.accept_run(), Outcome::Cancel);
        assert_eq!(p.accept_insert(), Outcome::Cancel);
    }

    #[test]
    fn enter_runs_and_tab_inserts() {
        let p = picker();
        assert!(matches!(p.accept_run(), Outcome::Run(c) if c.alias == "deploy"));
        assert!(matches!(p.accept_insert(), Outcome::Insert(c) if c.alias == "deploy"));
    }
}
