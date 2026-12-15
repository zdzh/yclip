use std::fs;
use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

pub fn expand_tilde(pattern: &str) -> String {
    if pattern == "~" {
        return home().to_string_lossy().into_owned();
    }
    if let Some(rest) = pattern.strip_prefix("~/") {
        return home().join(rest).to_string_lossy().into_owned();
    }
    pattern.to_string()
}

fn segments(s: &str) -> Vec<&str> {
    s.split('/').filter(|s| !s.is_empty()).collect()
}

/// Case-insensitive glob match of one path segment (`*` and `?` wildcards).
fn segment_matches(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().flat_map(|c| c.to_lowercase()).collect();
    let t: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn glob_segments(pat: &[&str], text: &[&str]) -> bool {
    match pat.first() {
        None => text.is_empty(),
        Some(p) if *p == "**" => (0..=text.len()).any(|i| glob_segments(&pat[1..], &text[i..])),
        Some(p) => {
            !text.is_empty()
                && segment_matches(p, text[0])
                && glob_segments(&pat[1..], &text[1..])
        }
    }
}

/// `*` matches within one directory segment, `**` matches any number of them.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let pat = segments(pattern);
    let text = segments(path);
    glob_segments(&pat, &text)
}

fn has_wildcard(s: &str) -> bool {
    s.contains('*') || s.contains('?')
}

/// Resolve the literal prefix of a pattern (everything before the first
/// wildcard segment) on disk, so a symlinked `~/work` still matches the
/// physical path that `cwd` reports.
fn canonicalize_pattern(pattern: &str) -> String {
    let leading_slash = pattern.starts_with('/');
    let segs = segments(pattern);
    let tail_start = segs.iter().take_while(|s| !has_wildcard(s)).count();
    let literal = &segs[..tail_start];
    let rest = &segs[tail_start..];
    let mut base = PathBuf::from(if leading_slash { "/" } else { "" });
    for l in literal {
        base.push(l);
    }
    let base = fs::canonicalize(&base).unwrap_or(base);
    let mut out = base.to_string_lossy().into_owned();
    if !rest.is_empty() {
        if !out.ends_with('/') {
            out.push('/');
        }
        out.push_str(&rest.join("/"));
    }
    out
}

pub fn specificity(pattern: &str) -> (u8, usize) {
    let literal = pattern.chars().filter(|c| *c != '*' && *c != '?').count();
    (1, literal)
}

pub fn git_common_dir(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--git-common-dir"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        return None;
    }
    let p = PathBuf::from(&s);
    let abs = if p.is_absolute() { p } else { path.join(p) };
    fs::canonicalize(&abs).ok()
}

/// A **Scope** matches a working directory when any ancestor of the directory
/// (including the directory itself) matches the pattern, or when the pattern
/// names a directory that belongs to the same git repository (which is what
/// makes a **Scope** apply inside a worktree of it).
pub fn scope_matches(pattern: &str, cwd: &Path) -> bool {
    let expanded = expand_tilde(pattern);
    let canonical = canonicalize_pattern(&expanded);

    let mut bases: Vec<PathBuf> = vec![cwd.to_path_buf()];
    if let Ok(c) = fs::canonicalize(cwd)
        && c != cwd {
            bases.push(c);
        }    for base in &bases {
        for anc in base.ancestors() {
            let s = anc.to_string_lossy();
            if glob_match(&expanded, &s) || glob_match(&canonical, &s) {
                return true;
            }
        }
    }

    if !has_wildcard(&expanded) {
        let scope_dir = PathBuf::from(&canonical);
        if let (Some(a), Some(b)) = (git_common_dir(&scope_dir), git_common_dir(cwd))
            && a == b {
                return true;
            }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_matches_one_segment_and_does_not_cross() {
        assert!(glob_match("/work/*", "/work/yclip"));
        assert!(!glob_match("/work/*", "/work/yclip/src"));
        assert!(!glob_match("/work/*", "/work"));
    }

    #[test]
    fn double_star_matches_any_depth() {
        assert!(glob_match("/work/**", "/work"));
        assert!(glob_match("/work/**", "/work/a"));
        assert!(glob_match("/work/**", "/work/a/b/c"));
        assert!(glob_match("/**/src", "/work/yclip/src"));
    }

    #[test]
    fn matching_is_case_insensitive() {
        assert!(glob_match("/Work/*", "/work/yclip"));
        assert!(glob_match("/work/*", "/WORK/YCLIP"));
    }

    #[test]
    fn question_mark_matches_one_char() {
        assert!(glob_match("/a?c", "/abc"));
        assert!(!glob_match("/a?c", "/abbc"));
    }

    #[test]
    fn scope_applies_to_descendants() {
        let cwd = Path::new("/tmp/yclip-scope-test/a/b");
        assert!(scope_matches("/tmp/yclip-scope-test", cwd));
        assert!(scope_matches("/tmp/yclip-scope-test/a", cwd));
        assert!(!scope_matches("/tmp/yclip-scope-test/z", cwd));
    }

    #[test]
    fn scope_glob_applies_to_descendants() {
        let cwd = Path::new("/tmp/yclip-scope-test/a/b");
        assert!(scope_matches("/tmp/yclip-scope-test/*", cwd));
        assert!(scope_matches("/tmp/yclip-scope-test/*/b", cwd));
        assert!(!scope_matches("/tmp/other/*", cwd));
    }

    #[test]
    fn specificity_prefers_literal_segments() {
        assert!(specificity("/work/yclip") > specificity("/work/*"));
        assert!(specificity("/work/*") > specificity("/**"));
    }

    #[test]
    fn expand_tilde_only_touches_leading_tilde() {
        let h = home().to_string_lossy().into_owned();
        assert_eq!(expand_tilde("~/x"), format!("{h}/x"));
        assert_eq!(expand_tilde("~"), h);
        assert_eq!(expand_tilde("/a/~/b"), "/a/~/b");
    }
}
