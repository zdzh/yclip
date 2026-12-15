# The config file is the single source of truth

Every **Command** lives in one hand-editable TOML file (`~/.config/yclip/config.toml`). `yclip add/edit/rm` are read-modify-write editors of that file; there is no database, no index, and no cache.

The file must stay diffable and commitable, so a **Command** is defined only by what a human needs to read it. The cost — reparsing the whole file on every invocation — is nothing at a few dozen **Command**s, and it keeps the tool's state inspectable with `cat`.

Consequence: `yclip` keeps no usage history — no last-used timestamps, no recency ranking. Any such record would be a second source of truth with its own write concurrency and cleanup, and the **Picker** orders **Command**s by their position in the config.

Considered Options: SQLite (rejected: opaque to `git diff`, and it buys nothing until the collection is large); a usage-history store (rejected for the same reason).
