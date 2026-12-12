@AGENTS.md

For Chaldea installation or upgrades, read [docs/install.md](docs/install.md) before making changes. Preserve the target project's existing CLAUDE.md and its AGENTS.md import; the package installer does not modify CLAUDE.md.

Use `chal:run` for the complete approved workflow, `chal:route` to select and execute a skill, and `chal:init` for project setup, version comparison, and necessary upgrades in the same task. Missing managed version declarations mean unversioned legacy. Compare actual metadata too; do not downgrade newer installations. After successful setup/upgrade, record the selected VERSION (current source: 0.16.0). Comparison-only requests never change files or migrate names.

Native plugin commands are `/chal:<name>`; portable installations expose `chal-<name>` skills. Read [README.md](README.md) for discovery and invocation boundaries and [skills/catalog.json](skills/catalog.json) for the inventory. Project-local state migration preserves original bytes in non-clobbering backups and never rewrites arbitrary user configuration. English documentation does not force English replies: support English and Korean requests and respond in the user's chosen language. Source changes do not authorize home installation updates, lifecycle hooks, commits, pushes, tags, or automatic merge.
