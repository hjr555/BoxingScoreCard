# Architecture & Dependencies

## Workspace Boundaries
- Keep `crates/boxing-core` completely frontend-agnostic (domain models, non-blocking `MatchTimer`, persistence, settings, Dropbox sync, and `ScoringService`). Never depend on `ratatui`, `crossterm`, or terminal I/O in `boxing-core`.
- Keep terminal UI concerns in `crates/boxing-tui` (binary `boxing`: CLI parsing & event loop in `main.rs`, state & background workers in `app.rs`, rendering & screenshot generation in `ui.rs`).
- Target Rust edition 2021 (MSRV 1.75+).

## Lean Dependencies & Offline Testability
- Avoid adding native-TLS/HTTP crates (e.g., `reqwest`, `openssl`) so cross-platform release builds (Linux, Windows, macOS Intel & Apple Silicon) remain fast and self-contained.
- Perform external HTTP calls via `curl` with explicit timeouts (see `CurlDropboxTransport` in `crates/boxing-core/src/dropbox.rs` and release checks in `crates/boxing-tui/src/app.rs`), and keep PKCE S256 crypto (`sha256`, `base64url_encode`) pure Rust.
- Abstract external I/O behind traits (`MatchRepository`, `DropboxTransport`) so unit tests run deterministically offline without touching real files or networks.

## Domain & Storage Invariants
- **Walkout vs Official Scoring**: Round `0` (`WALKOUT_ROUND_NUMBER`) is the pre-fight walkout and is intentionally excluded from `BoxingMatch::total_scores()`. Re-opening walkout mid-match or after completion must preserve `resume_round` and `outcome`.
- **Zero-Friction Live Scoring**: Keep match creation and live scoring minimal; optional metadata (such as fighter BoxRec IDs) must remain post-hoc and never be required before starting or scoring a fight.
- **Advisory Timer & Completed-Fight Freeze**: `MatchTimer` is non-blocking; never prevent manual scoring, round lock-ins, or match completion based on timer phase. Once a fight is complete (`BoxingMatch::is_complete()`, via stoppage `TKO`/`RTD`/`KO`/`DQ`/`TD`, `Decision`, or final round lock-in), `active_round` must be `None` and reopening the match in `App::start_scoring_match` must keep the timer paused in `TimerPhase::Completed` (`00:00`)—never restarting the clock.
- **Atomic Persistence**: Both `JsonMatchRepository` and `JsonSettingsRepository` must write to `*.json.tmp` and atomically `fs::rename` over the target file.

# UI & Copy Guidelines

## No Prompt or Implementation Bleed-Through
- Never expose prompt phrasing, spec terminology, or internal architecture/backend details in user-facing UI text, CLI `--help` output, or `README.md` (e.g., avoid `"Saved Matches (JSON Backend)"`, `"Loose Prompt"`, `"MVP"`, or `"Optional ... after the fact"`).
- Keep all titles, labels, and status messages strictly in the user's domain language.

## Concise `[K]ey` Shortcut Notation
- Use compact inline bracketed-key labels for menus, buttons, and status bars (e.g., `[N]ew`, `[O]pen`, `[D]elete`, `[B]oxRec`, `[S]ettings`, `[F]inish`, `[Q]uit`, `[P]ause`) rather than verbose sentences like `"Press [N] to create a new match"`.
- Keep status bar messages brief and avoid duplicating shortcut hints that are already visible in the footer.
- Group action bar shortcuts logically with visual separators (`│`), and hide active-round scoring/timer shortcuts when a fight is already complete.

## Table Alignment, Dates & Single Source of Truth
- **Date Format & Ordering**: Display match-list dates year-first as `YYYY Mon DD` (`%Y %b %d`, e.g., `2024 Oct 16`), and sort match lists in reverse chronological order (most recent first). Keep `BoxingMatch::title()` formatted as `Fighter A v Fighter B (DD Mon YYYY)` (`%d %b %Y`, verified by `test_title_format`). Use the structured `NaiveDate` picker in New Match (`←`/`→` day, `[`/`]` month, `-`/`+` year, `t` today) so date input is never ambiguous freetext.
- **Fixed-Pivot Column Alignment**:
  - In the `Match` column, right-align Fighter 1 and left-align Fighter 2 around a fixed vertical `v` separator (`{:>max_a} v {:<b}`), keeping clickable BoxRec links aligned to each fighter's name.
  - In the `Scorecard` column, align numeric totals around a fixed `-` separator (`{:>3} - {:<3}`) without repeating fighter names.
- **No Redundant Information & Clear Scorecard Spacing**: Do not repeat fighter names or total scores multiple times in the same view. On completed fights, display explicit `WINNER` / `LOSER` / `DRAW` badges inside each fighter's card rather than generic `"FINAL"` labels. Maintain blank spacer rows in the scorecard table after `Walkout`, before `Result`, and before `TOTAL`.

## TUI Runtime & Interaction Safety
- **Terminal Cleanup**: Keep `restore_terminal()` (and the panic hook in `crates/boxing-tui/src/main.rs`) undoing every terminal mode enabled at startup (raw mode, mouse capture, alternate screen).
- **Non-Blocking Event Loop**: Never run network calls on the TUI event loop thread. Spawn background `std::thread` workers communicating via `std::sync::mpsc` channels polled in `App::on_tick` (as with `release_check_rx` and `dropbox_event_rx`).
- **Clickable Regions & Modal Isolation**: Rebuild `App::clickable_links` every frame in `ui::draw`. When rendering modals (`NewMatch`, `EditBoxRec`, `FinishMatch`, `Settings`) over a background screen, call `app.clickable_links.clear()` after drawing the background so underlying links cannot be clicked through the overlay.

# Settings, Secrets & Dropbox Sync

## Local Settings & Git Hygiene
- Store `settings.json` beside the active matches file via `JsonSettingsRepository::for_matches_path`.
- `.gitignore` ignores all `*.json` and `*.json.tmp` files except `!matches.test.json`. Never commit `matches.json`, `settings.json`, Dropbox app keys, or OAuth tokens.
- Never display stored `access_token` or `refresh_token` values in plaintext in the Settings modal; show masked placeholders while accepting fresh input.

## Two-Way Sync & OAuth2 Invariants
- Use Dropbox OAuth2 PKCE (RFC 7636 S256, `token_access_type=offline`) with automatic 401 token refresh whenever `refresh_token` and `app_key` are configured.
- `merge_matches` and `resolve_match_conflict` must prefer the more progressed match state (completion, locked round count, active round number, walkout presence, active deductions), preserve non-empty BoxRec IDs and walkout scores from either side, honour `deleted_match_ids` tombstones so deleted matches are not resurrected, and return matches sorted reverse-chronologically.
- Keep `test_pkce_rfc7636_s256_challenge`, `test_merge_matches_and_conflict_resolution`, `test_dropbox_client_sync_and_token_refresh`, and `test_settings_modal_rendering_and_dropbox_configuration` passing.

# Testing, Documentation & Screenshots

## Verification & Local Development
- Run `cargo test` (CI runs `cargo test --locked` and `cargo build --release --locked --bin boxing`).
- Develop against the tracked test dataset without touching `matches.json` via `./start-test` (`cargo run --release --bin boxing -- --test`) or `--file <path>`.
- Keep all TUI and core unit tests self-contained and offline (in-memory fixtures, `TestBackend`, mock transports — never require a local `matches.json` or live internet access).

## Documentation & Screenshots (`README.md`)
- Maintain clear getting-started instructions (pre-built release downloads, running via `cargo`, local installation, `--test` / `--file` usage, and running tests).
- Keep keyboard shortcut tables in `README.md` synchronized with actual TUI keybindings across all screens and modals (`Matches`, `Scoring`, `Finish Match`, `Settings`).
- Whenever UI rendering or version numbers change, regenerate the SVG screenshots in `docs/` via `cargo test -p boxing-tui -- --ignored generate_readme_screenshots`.

# Versioning & Storage Compatibility

## Semantic Versioning (`v0.1.0`+) & Releases
- Follow Semantic Versioning (`MAJOR.MINOR.PATCH`) in workspace `Cargo.toml` and git tags (`vX.Y.Z`).
- When cutting a release, update workspace `Cargo.toml`, `Cargo.lock` (required by `--locked` in CI), and `.github/workflows/release.yml` default tag together, and reference closed issues (`Fixes #N`) in commit messages so generated GitHub Release notes include direct commits and issues between tags.

## Backwards-Compatible Serialization
- Maintain backwards compatibility with `matches.json` files created by `v0.1.0` and all subsequent releases, as well as `settings.json`:
  - Always use `#[serde(default)]` (or `#[serde(alias = "...")]`) when adding or evolving fields on serialized structs (`BoxingMatch` including `revision`, `RoundScore`, `ActiveRound`, `MatchOutcome`, `FinishMethod`, `AppSettings` including `welcome_dismissed`, `DropboxSettings`).
  - Never remove or rename serialized fields/enum variants without a backwards-compatible serde alias or migration path.
  - Keep `test_v0_1_0_matches_json_backwards_compatibility` in `crates/boxing-core/src/lib.rs` passing at all times, and add new snapshot tests when introducing schema additions in future versions.

## Test Database (`matches.test.json`) Integrity
- Never use placeholder or unverified `boxrec_id` values in `matches.test.json`. Verify fighter BoxRec IDs against authoritative sources (e.g., Wikidata property `P1967` / BoxRec profiles) and keep `test_matches_test_json_integrity` in `crates/boxing-core/src/lib.rs` passing.
