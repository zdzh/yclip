//! End-to-end tests that drive the real binary through a real shell.
//! Shells that are not installed are skipped rather than failed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn yclip_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_yclip"))
}

fn have(shell: &str) -> bool {
    Command::new(shell)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

struct Sandbox {
    root: PathBuf,
    home: PathBuf,
    config: PathBuf,
    work: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let root = std::env::temp_dir().join(format!(
            "yclip-it-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        let config = root.join("config.toml");
        let work = root.join("work/yclip");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&work).unwrap();
        Sandbox {
            root,
            home,
            config,
            work,
        }
    }

    fn write_config(&self, body: &str) {
        fs::write(&self.config, body).unwrap();
    }

    /// Runs `yclip` directly, outside any shell integration.
    fn yclip(&self, args: &[&str]) -> Output {
        Command::new(yclip_bin())
            .args(args)
            .current_dir(&self.work)
            .env("YCLIP_CONFIG", &self.config)
            .env("HOME", &self.home)
            .output()
            .unwrap()
    }

    /// Runs a script inside a real shell that has yclip's integration loaded.
    fn shell(&self, shell: &str, script: &str) -> Output {
        let bin_dir = yclip_bin().parent().unwrap().to_path_buf();
        let path = format!(
            "{}:{}",
            bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let init = match shell {
            "fish" => "eval (command yclip init fish | string collect)\n".to_string(),
            other => format!("eval \"$(command yclip init {other})\"\n"),
        };
        let full = format!("{init}{script}");
        Command::new(shell)
            .arg("-c")
            .arg(full)
            .current_dir(&self.work)
            .env("YCLIP_CONFIG", &self.config)
            .env("HOME", &self.home)
            .env("PATH", path)
            .env_remove("YCLIP_SHELL")
            .env_remove("SHELL")
            .output()
            .unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const SHELLS: [&str; 3] = ["zsh", "bash", "fish"];

#[test]
fn init_snippet_parses_in_every_installed_shell() {
    for shell in SHELLS {
        if !have(shell) {
            continue;
        }
        let s = Sandbox::new("init");
        let out = s.shell(shell, "yclip list\nexit 0\n");
        assert!(
            out.status.success(),
            "{shell}: snippet failed\nstdout: {}\nstderr: {}",
            stdout(&out),
            stderr(&out)
        );
    }
}

#[test]
fn an_alias_runs_through_the_shell_function() {
    for shell in SHELLS {
        if !have(shell) {
            continue;
        }
        let s = Sandbox::new("run");
        s.write_config(
            r#"
[[commands]]
alias = "hi"
command = "echo hello-from-yclip"
description = "says hi"
"#,
        );
        let out = s.shell(shell, "yclip hi\n");
        assert!(
            stdout(&out).contains("hello-from-yclip"),
            "{shell}: {}\nstderr: {}",
            stdout(&out),
            stderr(&out)
        );
    }
}

#[test]
fn extra_arguments_are_appended_to_the_command() {
    for shell in SHELLS {
        if !have(shell) {
            continue;
        }
        let s = Sandbox::new("args");
        s.write_config(
            r#"
[[commands]]
alias = "say"
command = "echo got"
description = "echoes its args"
"#,
        );
        let out = s.shell(shell, "yclip say one 'two words'\n");
        let text = stdout(&out);
        assert!(text.contains("got one two words"), "{shell}: {text}");
    }
}

#[test]
fn a_command_body_can_use_pipes_and_subshells() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("pipes");
    s.write_config(
        r#"
[[commands]]
alias = "count"
command = "printf 'a\\nb\\nc\\n' | wc -l | tr -d ' '"
description = "pipes"
"#,
    );
    let out = s.shell("zsh", "yclip count\n");
    assert!(stdout(&out).contains('3'), "{}", stdout(&out));
}

#[test]
fn the_commands_exit_code_reaches_the_shell() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("exit");
    s.write_config(
        r#"
[[commands]]
alias = "boom"
command = "(exit 7)"
description = "fails"
"#,
    );
    // A bare `exit 7` would take the user's shell down with it — commands are
    // eval'ed in the parent shell, which is the whole point of ADR-0001.
    let out = s.shell("zsh", "yclip boom\necho rc=$?\n");
    assert!(stdout(&out).contains("rc=7"), "{}", stdout(&out));
}

#[test]
fn a_scoped_command_is_reported_out_of_scope_when_it_does_not_apply() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("scope");
    s.write_config(r#"
[[commands]]
alias = "deploy"
command = "echo deployed"
description = "d"
scope = "/some/other/place"
"#);
    let out = s.shell("zsh", "yclip deploy\necho rc=$?\n");
    let text = stdout(&out);
    assert!(text.contains("rc=1"), "{text}");
    assert!(stderr(&out).contains("not in scope"), "{}", stderr(&out));
    assert!(stderr(&out).contains("/some/other/place"), "{}", stderr(&out));
}

#[test]
fn a_scoped_command_applies_inside_its_directory() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("inscope");
    // The sandbox work dir is <root>/work/yclip
    let pattern = s.root.join("work/*");
    s.write_config(&format!(
        r#"
[[commands]]
alias = "deploy"
command = "echo deployed-here"
description = "d"
scope = "{}"
"#,
        pattern.display()
    ));
    let out = s.shell("zsh", "yclip deploy\n");
    assert!(stdout(&out).contains("deployed-here"), "{}", stdout(&out));
}

#[test]
fn print_shows_the_command_without_running_it() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("print");
    s.write_config(
        r#"
[[commands]]
alias = "hi"
command = "echo must-not-run"
description = "d"
"#,
    );
    let out = s.shell("zsh", "yclip --print hi\n");
    let text = stdout(&out);
    assert!(text.contains("echo must-not-run"), "{text}");
    // printed, not executed
    assert_eq!(text.matches("must-not-run").count(), 1, "{text}");
}

#[test]
fn a_scoped_command_shadows_the_global_one() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("shadow");
    s.write_config(&format!(
        r#"
[[commands]]
alias = "deploy"
command = "echo global"
description = "d"

[[commands]]
alias = "deploy"
command = "echo local"
description = "d"
scope = "{}"
"#,
        s.root.join("work/*").display()
    ));
    let out = s.shell("zsh", "yclip deploy\n");
    assert!(stdout(&out).contains("local"), "{}", stdout(&out));
}

#[test]
fn subcommands_pass_through_the_shell_function() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("sub");
    s.write_config(
        r#"
[[commands]]
alias = "hi"
command = "echo x"
description = "says hi"
"#,
    );
    let out = s.shell("zsh", "yclip list\n");
    let text = stdout(&out);
    assert!(text.contains("hi"), "{text}");
    assert!(text.contains("says hi"), "{text}");
}

#[test]
fn list_hides_out_of_scope_commands_unless_all() {
    let s = Sandbox::new("list");
    s.write_config(
        r#"
[[commands]]
alias = "here"
command = "echo x"
description = "global one"

[[commands]]
alias = "elsewhere"
command = "echo x"
description = "scoped away"
scope = "/nope/nope"
"#,
    );
    let scoped = stdout(&s.yclip(&["list"]));
    assert!(scoped.contains("here"));
    assert!(!scoped.contains("elsewhere"), "{scoped}");

    let all = stdout(&s.yclip(&["list", "-a"]));
    assert!(all.contains("here"));
    assert!(all.contains("elsewhere"), "{all}");
}

#[test]
fn list_json_is_machine_readable() {
    let s = Sandbox::new("json");
    s.write_config(
        r#"
[[commands]]
alias = "hi"
command = "echo x"
description = "says hi"
"#,
    );
    let out = s.yclip(&["list", "--json"]);
    let text = stdout(&out);
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed[0]["alias"], "hi");
    assert_eq!(parsed[0]["in_scope"], true);
}

#[test]
fn add_then_rm_roundtrips_through_the_config_file() {
    let s = Sandbox::new("addrm");
    let out = s.yclip(&[
        "add",
        "hello",
        "echo hello",
        "--desc",
        "greets",
        "--scope",
        "/tmp/*",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = fs::read_to_string(&s.config).unwrap();
    assert!(text.contains("alias = \"hello\""), "{text}");
    assert!(text.contains("scope = \"/tmp/*\""), "{text}");

    // the saved command resolves inside /tmp
    let listed = stdout(&s.yclip(&["list", "-a"]));
    assert!(listed.contains("hello"));

    let rm = s.yclip(&["rm", "hello"]);
    assert!(rm.status.success(), "{}", stderr(&rm));
    assert!(!fs::read_to_string(&s.config).unwrap().contains("hello"));
}

#[test]
fn add_refuses_to_clobber_an_existing_alias_without_force() {
    let s = Sandbox::new("clobber");
    s.yclip(&["add", "a", "echo one", "--desc", "d"]);
    let again = s.yclip(&["add", "a", "echo two", "--desc", "d"]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("already exists"), "{}", stderr(&again));

    let forced = s.yclip(&["add", "a", "echo two", "--desc", "d", "--force"]);
    assert!(forced.status.success(), "{}", stderr(&forced));
    let text = fs::read_to_string(&s.config).unwrap();
    assert!(text.contains("echo two"), "{text}");
}

#[test]
fn edit_changes_fields_and_clear_scope_makes_a_command_global() {
    let s = Sandbox::new("edit");
    s.yclip(&["add", "a", "echo one", "--desc", "d", "--scope", "/tmp/*"]);
    let e = s.yclip(&["edit", "a", "--command", "echo changed"]);
    assert!(e.status.success(), "{}", stderr(&e));
    assert!(fs::read_to_string(&s.config).unwrap().contains("echo changed"));

    let c = s.yclip(&["edit", "a", "--clear-scope"]);
    assert!(c.status.success(), "{}", stderr(&c));
    let text = fs::read_to_string(&s.config).unwrap();
    assert!(!text.contains("scope"), "{text}");
}

#[test]
fn a_broken_config_file_stops_execution_with_a_located_error() {
    if !have("zsh") {
        return;
    }
    let s = Sandbox::new("broken");
    s.write_config("this is = not valid toml [[[\n");
    let out = s.shell("zsh", "yclip anything\necho rc=$?\n");
    assert!(stdout(&out).contains("rc=1"), "{}", stdout(&out));
    assert!(
        stderr(&out).contains("invalid config"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn reserved_subcommand_names_are_rejected_as_aliases() {
    let s = Sandbox::new("reserved");
    let out = s.yclip(&["add", "list", "echo x", "--desc", "d"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("reserved"), "{}", stderr(&out));
}

#[test]
fn a_missing_config_file_is_an_empty_config_not_an_error() {
    let s = Sandbox::new("empty");
    let out = s.yclip(&["list"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn worktrees_of_a_scoped_repo_are_the_same_directory() {
    if !have("zsh") {
        return;
    }
    // Only meaningful if git is available.
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let s = Sandbox::new("worktree");
    let repo = s.root.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str], cwd: &Path| {
        Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .unwrap()
    };
    git(&["init", "-q"], &repo);
    fs::write(repo.join("f"), "x").unwrap();
    git(&["add", "."], &repo);
    git(&["commit", "-qm", "init"], &repo);
    let wt = s.root.join("repo-wt");
    let added = git(&["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "feat"], &repo);
    if !added.status.success() {
        return; // git too old or worktree creation unavailable
    }

    s.write_config(&format!(
        r#"
[[commands]]
alias = "deploy"
command = "echo from-worktree-check"
description = "d"
scope = "{}"
"#,
        repo.display()
    ));
    let out = Command::new("zsh")
        .arg("-c")
        .arg("eval \"$(command yclip init zsh)\"\nyclip deploy\n")
        .current_dir(&wt)
        .env("YCLIP_CONFIG", &s.config)
        .env("HOME", &s.home)
        .env(
            "PATH",
            format!(
                "{}:{}",
                yclip_bin().parent().unwrap().display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .env_remove("YCLIP_SHELL")
        .env_remove("SHELL")
        .output()
        .unwrap();
    assert!(
        stdout(&out).contains("from-worktree-check"),
        "stdout: {}\nstderr: {}",
        stdout(&out),
        stderr(&out)
    );
}
