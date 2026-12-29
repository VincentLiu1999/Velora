# Velora development rules

Velora is an independent Windows 10/11 x64 project. Do not import company project conventions or data.

## Language and localization

- Use English for identifiers, comments, diagnostics, test names, documentation, and Conventional Commit messages. Use the imperative mood, e.g. `feat(ui): add language preferences`.
- Keep README.md and CHANGELOG.md bilingual, with equivalent English and Simplified Chinese content. All other developer documents are English only.
- Ship English and Simplified Chinese UI together. Use English source text with Slint `@tr` and UTF-8 gettext catalogs for translations. Do not hard-code translated sentences in Rust or Slint. Product names and language self-names are not translatable copy.
- Keep the Windows locale as the default, with English as the fallback. Verify switching at runtime, keyboard access, long labels and persistence across restarts.

## Scope and quality

- Develop the native client with Rust and Slint. Keep platform integration separate from the UI. Do not invent live status or route traffic in the preview.
- Prefer event-driven updates, bounded buffers and no idle polling. Measure release builds before making performance claims.
- New dependencies may be introduced without asking. Check maintenance, licensing, transitive cost and necessity. Keep Cargo.lock current.
- Do not put credentials, endpoints, subscription data, network logs, local paths or private configuration into source control. Keep preferences under the current user's local application data directory.
- Run formatting, strict Clippy, tests and a locked release build before handoff. See README.md for commands. When changing the UI, check both themes and languages on Windows.

## Local commits

- After verifying a task, proactively commit all project changes belonging to it. No file selection or per-commit confirmation is required for Velora.
- Include source, tests, localization, assets, lockfiles, documentation, repository configuration and maintenance rules (including `.gitignore` and `AGENTS.md`). Review the diff first. Keep unrelated work, secrets, private runtime data and build artifacts out of the commit.
- Use focused English Conventional Commits and verify the working tree afterward. Do not push, publish a release or change repository visibility without an explicit request.
