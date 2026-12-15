# Shell integration via `eval`, not a spawned subshell

`yclip` is installed as a shell function — `yclip() { eval "$(command yclip __eval "$@")"; }` — emitted by `yclip init <shell>`. The Rust binary never executes a **Command** itself; it prints shell code, and the parent shell `eval`s it.

This is deliberate. Spawning a subshell from the binary would be simpler and would have no injection surface, but then a **Command** could never `cd` the user's shell or export environment variables into it. We accepted the install step and the `eval` footgun in exchange for that reach.

Considered Options: a self-contained binary that spawns `$SHELL -c` (rejected: cannot reach the parent shell).
