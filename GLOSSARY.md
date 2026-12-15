# yclip

A command-line tool that stores saved shell scripts under short names and runs them, optionally restricted to particular directories.

## Language

**Command**:
A saved shell script that is run by typing its **Alias**. Stored with a human-readable description of what it does.
_Avoid_: Script, Snippet, Entry, Favorite

**Alias**:
The short name that invokes a **Command**. Typed by the user; unique within a **Scope**.
_Avoid_: Keyword, Shortcut, Bind, Key

**Scope**:
The optional working-directory restriction on a **Command**. A **Command** with no **Scope** is global and applies everywhere; a **Command** with a **Scope** applies only where the **Scope** matches.
_Avoid_: Working directory, Path filter, Target directory

**In scope**:
A **Command** is in scope when it has no **Scope**, or when its **Scope** matches the current working directory. Only in-scope **Command**s can be run or completed.
_Avoid_: Active, Valid, Visible, Enabled

**Picker**:
The full-screen interactive list of **Command**s, narrowed by typing. The default surface when `yclip` is run with no subcommand.
_Avoid_: Dropdown, Menu, Selector, TUI
