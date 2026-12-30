# Velora development rules

Velora is an independent, public Windows 10/11 x64 project licensed under GPL-3.0-only. Do not import company project conventions or data.

## Language and localization

- Use English for identifiers, comments, diagnostics, test names, documentation, and Conventional Commit messages. Use the imperative mood, e.g. `feat(ui): add language preferences`.
- Keep README.md and CHANGELOG.md bilingual, with equivalent English and Simplified Chinese content. All other developer documents are English only.
- Ship English and Simplified Chinese UI together. Use English source text with Slint `@tr` and UTF-8 gettext catalogs for translations. Do not hard-code translated sentences in Rust or Slint. Product names and language self-names are not translatable copy.
- Keep the Windows locale as the default, with English as the fallback. Verify switching at runtime, keyboard access, long labels and persistence across restarts.

## Scope and quality

- Develop the native client with Rust and Slint. Keep platform integration separate from the UI. Do not invent live status or route traffic in the preview.
- Prefer event-driven updates, bounded buffers and no idle polling. Measure release builds before making performance claims.
- New dependencies may be introduced without asking. Check maintenance, licensing, transitive cost and necessity. Keep Cargo.lock current.
- Keep the original GNU GPL v3 text in `LICENSE`. Record third-party terms in `THIRD_PARTY_NOTICES.md` and check compatibility with GPL-3.0-only when changing dependencies, artwork or generated code.
- Do not put credentials, endpoints, subscription data, network logs, local paths or private configuration into source control. Keep preferences under the current user's local application data directory.
- Treat commit metadata, issues, CI logs and artifacts as public. Use a GitHub no-reply address for automated commits. Do not expose publishing credentials or write permissions to untrusted pull requests.
- Run formatting, strict Clippy, tests and a locked release build before handoff. See README.md for commands. When changing the UI, check both themes and languages on Windows.

## Commits and pushes

- After verifying a task, proactively commit all project changes belonging to it. No file selection or per-commit confirmation is required for Velora.
- Include source, tests, localization, assets, lockfiles, documentation, repository configuration and maintenance rules (including `.gitignore` and `AGENTS.md`). Review the diff first. Keep unrelated work, secrets, private runtime data and build artifacts out of the commit.
- Use focused English Conventional Commits and verify the working tree afterward. The owner authorizes proactive commits and pushes of verified Velora work to the public `VincentLiu1999/Velora` repository without per-task confirmation.
- Confirm the remote URL and outgoing commits before pushing. Use a normal fast-forward push to the intended branch and verify the remote commit afterward. Stop on divergence or unrelated outgoing changes. Never force-push or change repository visibility under this authorization.

## Milestone releases

- The owner authorizes proactive GitHub Releases for completed, verified Velora milestones, not for every commit. Use the same public repository.
- Before publishing a binary, verify the full dependency and artwork inventory, distribute the applicable licenses and notices, and provide equivalent access at no extra charge to its complete Corresponding Source. Follow `docs/core-integration.md`. A public repository alone does not satisfy these checks.
- Confirm the release commit is available on the remote and matches the tested version. Use a fresh `vX.Y.Z` tag, never move an existing tag. Publish previews as pre-releases. Do not imply unfinished features are available.
- For distribution builds, use Rust `--remap-path-prefix` for the user profile and repository root. Test the remapped build and check the binary for embedded local paths before computing release checksums.
- Prepare bilingual release notes, the versioned Windows x64 release executable and SHA-256 checksums. State signing status. Review assets for private data. Upload to a draft, verify the assets, publish, then verify the remote tag and download. Report the URL and any verification gaps.
