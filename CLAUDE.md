@AGENTS.md

For Caldea installation or upgrades, read [docs/install.md](docs/install.md) before making changes. Preserve the target project's existing CLAUDE.md and its AGENTS.md import; the package installer does not modify CLAUDE.md.

Use `caldea:run` for the complete approved workflow, `caldea:route` to select and execute a skill, and `caldea:init` for project setup, version comparison and necessary upgrades in the same task. A missing Caldea version declaration in AGENTS means unversioned legacy; write the selected package VERSION (currently 0.4.0) after successful setup/upgrade, never automatically downgrade newer declarations or installed metadata, and keep comparison-only requests read-only. Plugin commands are `/caldea:<name>`; portable installs expose `caldea-<name>` skills. Read [README.md](README.md) for the distinction and [skills/catalog.json](skills/catalog.json) for the full inventory.
