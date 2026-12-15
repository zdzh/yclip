# yclip

Save shell scripts under short names and run them. A **Command** can be limited to directories by a **Scope**, so `yclip deploy` means different things in different repos.

```sh
yclip add deploy './scripts/deploy.sh' --desc 'Ship to production'
yclip add up 'docker compose up -d' --desc 'Bring the stack up' --scope '~/work/*'
```

## Install

```sh
cargo install --path .
```

Then put this in `~/.zshrc` / `~/.bashrc` / `config.fish`:

```sh
eval "$(yclip init)"
```

That installs the `yclip` shell function, tab completion, and — because a **Command** is `eval`ed in your own shell — `cd` and `export` inside a **Command** reach your session.

## Use

| Command | What it does |
| --- | --- |
| `yclip` | Open the **Picker** (fuzzy filter; ⏎ runs, Tab inserts on the prompt, Esc cancels) |
| `yclip <alias> [args…]` | Run a **Command**; extra args are appended to the body |
| `yclip --print <alias>` | Show what would run, without running it |
| `yclip list` / `yclip list -a` | Commands in scope here / every command |
| `yclip list --json` | Machine-readable listing |
| `yclip add <alias> <command> --desc … [--scope …]` | Save a **Command** (`--force` to replace) |
| `yclip edit <alias> [--command\|--desc\|--scope …]` | Change one field, or open `$EDITOR` on the config with no flags |
| `yclip edit <alias> --clear-scope` | Make a scoped **Command** global |
| `yclip rm <alias>` | Delete a **Command** |

## Config

`~/.config/yclip/config.toml` — hand-editable; `YCLIP_CONFIG` overrides the path.

```toml
[[commands]]
alias = "deploy"                  # required, no whitespace, not a reserved subcommand
command = "./scripts/deploy.sh"   # required, run through $SHELL -c
description = "Ship to production" # required
scope = "~/work/*"                # optional; a string or an array of strings
```

**Scope** matching: `*` within one directory, `**` across any number; `~` expands; case-insensitive; a **Command** is **in scope** when the pattern matches the working directory *or any ancestor of it*; and every git worktree of a repo counts as the repo itself.

When two in-scope **Commands** share an **Alias**, the most specific **Scope** wins. A reserved name (`add`, `edit`, `rm`, `list`, `pick`, `init`, `help`, `__eval`) can never be an **Alias**.

## Notes

`yclip` keeps no state outside the config file — no database, no cache, no usage history. The reasoning is in `docs/adr/`.

Because a **Command** is `eval`ed into your shell, `exit` in a **Command** exits your shell, and the `$SHELL` used to run a **Command** body is your current one.
