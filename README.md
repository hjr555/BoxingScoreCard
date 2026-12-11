# Boxing Scorecard

[![Latest Release](https://img.shields.io/github/v/release/hjr555/BoxingScoreCard?label=Download%20Latest%20Release&style=for-the-badge)](https://github.com/hjr555/BoxingScoreCard/releases/latest)

> **📦 [Download Pre-Built Executables (Windows, Linux, macOS)](https://github.com/hjr555/BoxingScoreCard/releases/latest)** — No Rust or build tools required! Visit the [**Releases Page**](https://github.com/hjr555/BoxingScoreCard/releases) to download and run the latest version directly.

Just for fun! I like scoring boxing matches when I watch them, and wanted a simple way to record these, and refer back to them.
Keyboard driven, round-by-round fight scores, pre-fight walkouts, round timers, and fight outcomes.

## Screenshots

**Matches Screen**
![Matches Screen](docs/matches-screen.svg)

**Live Round-by-Round Scoring**
![Scoring Screen](docs/scoring-screen.svg)

---

## Features

- **10-Point Must Scoring**: Starts both fighters at 10 points each round with single-keystroke point deductions (`-1`), restorations (`+1`), round lock-in, and multi-step undo.
- **Pre-Fight Walkout**: Score the ring walks before Round 1 (or revisit anytime with `0`) without affecting the official fight total.
- **Round & Break Timer**: Tracks 3-minute rounds, 1-minute breaks, and 10-second warnings. Automatically locks the previous round when the break finishes and the next round starts, without blocking manual scoring or resetting the clock.
- **Stoppages & Decisions**: Record `TKO`, `KO`, `RTD`, `DQ`, `TD`, or full-distance `DEC` outcomes at any point, with clear `WINNER` / `LOSER` status cards on completed fights.
- **BoxRec Lookup & Profiles**: Search BoxRec by fighter name (`Ctrl+F`) while creating a match to populate full fighter names and BoxRec IDs, or attach/open BoxRec profiles anytime (`b` to edit, `o` or click underlined fighter names to open).
- **Dropbox Cloud Sync**: Sync scorecards automatically across devices via the Dropbox API (`s` for Settings) using OAuth2 PKCE or an access token—no Dropbox desktop client required.
- **Release Update Indicator**: Displays the current version in the top bar and highlights update notifications (`u` or click) when a newer GitHub release is available.

---

## Getting Started

### Download & Run

Pre-built executables for **Windows**, **Linux**, and **macOS** (Apple Silicon & Intel) are available on the [**GitHub Releases**](https://github.com/hjr555/BoxingScoreCard/releases/latest) page:

| Platform | Download | How to Run |
| :--- | :--- | :--- |
| **Windows (x64)** | `boxing-windows-x86_64.exe` (or `.zip`) | Double-click `boxing-windows-x86_64.exe` or run it from PowerShell / Command Prompt |
| **Linux (x86_64)** | `boxing-linux-x86_64` (or `.tar.gz`) | `chmod +x boxing-linux-x86_64 && ./boxing-linux-x86_64` |
| **macOS (Apple Silicon)** | `boxing-macos-arm64` (or `.tar.gz`) | `chmod +x boxing-macos-arm64 && ./boxing-macos-arm64` |
| **macOS (Intel)** | `boxing-macos-x86_64` (or `.tar.gz`) | `chmod +x boxing-macos-x86_64 && ./boxing-macos-x86_64` |

By default, your scorecards are saved automatically to `matches.json` in the current directory.

---

## Quick Start: Scoring a Fight

1. **Create a Match**: Press `n` on the **Matches** screen, enter the two fighter names (or type a partial name and press `Ctrl+F` to search BoxRec and fill in the fighter's full name and BoxRec ID), adjust the date (`←`/`→` day, `[`/`]` month, `-`/`+` year, `t` today) and scheduled rounds (`←` / `→`), then press `Enter`.
2. **Score the Walkout**: Deduct points with `1` (Fighter 1) or `2` (Fighter 2), then press `Enter` to lock the walkout and start Round 1.
3. **Score Each Round**: Both fighters start each round at `10`. Press `1` or `2` to deduct points (`9`, `8`, etc.). Each round stays open through the 1-minute break and automatically locks when the bell rings for the next round—or press `Enter` / `Space` anytime to lock early without resetting the timer.
4. **Finish the Fight**: Locking the final scheduled round automatically computes a decision from your scorecard. If the fight ends early, press `f` to record a stoppage or technical decision.

---

## Keyboard Shortcuts

### Matches Screen

| Action | Shortcut |
| :--- | :--- |
| **New Match** | `n` |
| **Select Match** | `↑` / `↓`, `k` / `j`, `PgUp` / `PgDn`, `Home` / `End` |
| **Open Match** | `o` or `Enter` |
| **Delete Match** | `d` or `Delete` (`y` / `d` to confirm, `Esc` to cancel) |
| **BoxRec IDs & Profiles** | `b` (`o` inside modal to open profile in browser) |
| **Settings** | `s` |
| **Toggle Quick Guide** | `?` (`Esc` to hide) |
| **Open Update Release** | `u` (when update badge is shown) |
| **Quit** | `q` or `Ctrl+C` |

### New Match Modal

| Action | Shortcut |
| :--- | :--- |
| **Switch Field** | `Tab`, `Shift+Tab`, `↑`, or `↓` |
| **Search BoxRec by Fighter Name** | `Ctrl+F` on Fighter 1 / 2 (`↑`/`↓` select, `Enter` use, `Esc` back) |
| **Adjust Date** | `←` / `→` (Day), `[` / `]` (Month), `-` / `+` (Year), `t` (Today) |
| **Adjust Rounds** | `←` / `→` or `-` / `+` |
| **Next Field / Start Fight** | `Enter` |
| **Cancel** | `Esc` |

### Scoring Screen

| Action | Shortcut |
| :--- | :--- |
| **Deduct 1 pt (Fighter 1)** | `1` or `←` |
| **Restore 1 pt (Fighter 1)** | `w` (or `!`) |
| **Deduct 1 pt (Fighter 2)** | `2` or `→` |
| **Restore 1 pt (Fighter 2)** | `e` (or `@`) |
| **Lock Walkout / Round** | `Enter` or `Space` (official rounds also auto-lock at end of break) |
| **Scroll Scorecard** | `↑` / `↓`, `k` / `j`, `PgUp` / `PgDn`, `Home` / `End` |
| **Finish Match (Stoppage / Decision)** | `f` |
| **Edit Walkout Score** | `0` |
| **BoxRec IDs & Profiles** | `b` (`o` inside modal to open profile in browser) |
| **Undo Last Round / Result** | `u` |
| **Pause / Resume Timer** | `p` |
| **Next Timer Phase** | `t` |
| **Back to Matches** | `Esc` |
| **Quit** | `Ctrl+C` (or `Esc` then `q`) |

### Finish Match Modal

| Action | Shortcut |
| :--- | :--- |
| **Select Method** | `t` (TKO), `k` (KO), `r` (RTD), `q` (DQ), `d` (DEC / TD), `←` / `→`, or `Space` |
| **Select Winner** | `1` (Fighter 1), `2` (Fighter 2), `0` (Draw), `←` / `→`, or `Space` |
| **Adjust Round** | `-` / `[` (Earlier), `+` / `]` (Later), `←` / `→`, or `Space` |
| **Switch Field** | `Tab`, `Shift+Tab`, `↑`, or `↓` |
| **Confirm Result** | `Enter` |
| **Cancel** | `Esc` |

### Settings Modal

| Action | Shortcut |
| :--- | :--- |
| **Switch Field** | `Tab`, `Shift+Tab`, `↑`, or `↓` |
| **Toggle Sync / Select Action** | `←` / `→` (or `Space` on toggle / action) |
| **Authorize in Browser (OAuth2 PKCE)** | `Actions` → `[ Authorize ]` or `Ctrl+O` |
| **Sync Now** | `Actions` → `[ Sync Now ]` or `Ctrl+R` |
| **Clear Saved Tokens** | `Actions` → `[ Clear Token ]` (or `Delete` on empty token field) |
| **Save Settings / Run Action** | `Enter` |
| **Cancel** | `Esc` |

---

## Development & Testing

### Prerequisites

- [Rust](https://rustup.rs/) (edition 2021, 1.75+)

### Build & Run from Source

```bash
# Run in release mode (uses matches.json by default):
cargo run --release --bin boxing

# Install locally into ~/.cargo/bin:
cargo install --path crates/boxing-tui
```

### Switching Data Sources (`--test` / `--file`)

When developing or testing, you can point the app at a test database (`matches.test.json`) or any custom JSON file without touching your main `matches.json`:

```bash
# Launch with the test database (matches.test.json):
boxing --test
# or via cargo:
cargo run --release --bin boxing -- --test

# Launch with any custom JSON file (positional or --file / -f):
boxing path/to/custom.json
boxing --file path/to/custom.json
```

### Run Tests

```bash
cargo test
```

### Project Structure

- **`crates/boxing-core`**: Core domain library
  - [`BoxingMatch`](crates/boxing-core/src/models.rs): Match state, walkout and round scoring, outcomes (`TKO`, `KO`, `RTD`, `DQ`, `TD`, `DEC`), and undo logic.
  - [`MatchTimer`](crates/boxing-core/src/timer.rs): Round and break countdown timer with 10-second alerts.
  - [`BoxRecSearchClient`](crates/boxing-core/src/boxrec.rs): Fighter name lookup combining saved match history and Wikidata `P1967` BoxRec IDs.
  - [`MatchRepository`](crates/boxing-core/src/storage.rs) & [`JsonMatchRepository`](crates/boxing-core/src/storage.rs): Persistence trait and atomic JSON file storage.
  - [`AppSettings`](crates/boxing-core/src/settings.rs) & [`DropboxClient`](crates/boxing-core/src/dropbox.rs): Application settings persistence, OAuth2 PKCE authentication, and multi-device Dropbox sync.
  - [`ScoringService`](crates/boxing-core/src/service.rs): Application service coordinating match operations and storage.
- **`crates/boxing-tui`**: Terminal user interface (`ratatui` + `crossterm`).
