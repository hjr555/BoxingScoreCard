mod app;
mod ui;

use app::{App, FinishField, FormField, Screen, SettingsAction, SettingsField, RELEASES_URL};
use boxing_core::{
    FighterSide, FinishMethod, JsonMatchRepository, JsonSettingsRepository, ScoringService,
};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{
    env, io, panic,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), DisableMouseCapture, LeaveAlternateScreen);
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    Run { path: PathBuf, is_test_mode: bool },
    PrintHelp,
    PrintVersion,
}

fn is_test_dataset_path(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()) == Some("matches.test.json")
}

fn parse_cli_args(args: &[String]) -> Result<CliAction, String> {
    let mut json_path = PathBuf::from("matches.json");
    let mut is_test_mode = false;
    let mut idx = 0;

    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "--file" | "-f" => {
                if idx + 1 >= args.len() {
                    return Err(format!("Missing path after '{}'", arg));
                }
                json_path = PathBuf::from(&args[idx + 1]);
                idx += 2;
            }
            "--test" | "-t" => {
                json_path = PathBuf::from("matches.test.json");
                is_test_mode = true;
                idx += 1;
            }
            "--version" | "-V" => return Ok(CliAction::PrintVersion),
            "--help" | "-h" => return Ok(CliAction::PrintHelp),
            _ if arg.starts_with('-') => {
                return Err(format!(
                    "Unknown option '{}'. Run 'boxing --help' for usage.",
                    arg
                ));
            }
            _ => {
                json_path = PathBuf::from(arg);
                idx += 1;
            }
        }
    }

    is_test_mode = is_test_mode || is_test_dataset_path(&json_path);
    Ok(CliAction::Run {
        path: json_path,
        is_test_mode,
    })
}

fn print_help() {
    println!("Boxing Scorecard v{}", env!("CARGO_PKG_VERSION"));
    println!("Usage: boxing [file] [options]");
    println!();
    println!("Options:");
    println!("  -f, --file <path>   Use a custom matches JSON file (default: matches.json)");
    println!("  -t, --test          Use the sample database (matches.test.json)");
    println!("  -V, --version       Print version");
    println!("  -h, --help          Print help");
}

fn main() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let (json_path, is_test_mode) = match parse_cli_args(&args) {
        Ok(CliAction::Run { path, is_test_mode }) => (path, is_test_mode),
        Ok(CliAction::PrintVersion) => {
            println!("boxing {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Ok(CliAction::PrintHelp) => {
            print_help();
            return Ok(());
        }
        Err(msg) => {
            eprintln!("Error: {}", msg);
            std::process::exit(2);
        }
    };

    let file_label = json_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("matches.json")
        .to_string();
    let settings_repo = if is_test_mode {
        None
    } else {
        Some(JsonSettingsRepository::for_matches_path(&json_path))
    };
    let repo = JsonMatchRepository::new(json_path);
    let service = ScoringService::new(repo);
    let mut app = App::new(service);
    if is_test_mode {
        app.disable_dropbox_sync_for_test();
    } else if let Some(s_repo) = settings_repo {
        app.load_settings(s_repo);
        app.spawn_dropbox_sync_if_active();
    }
    app.spawn_release_check();
    if app.status_message == "Ready" {
        app.status_message = format!("Loaded {} ({} matches)", file_label, app.matches.len());
    }

    // Install panic hook so raw mode and alternate screen are always cleaned up on panic
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        restore_terminal();
        default_hook(panic_info);
    }));

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_event_loop(&mut terminal, &mut app);

    // Restore terminal
    restore_terminal();
    terminal.show_cursor()?;

    if let Err(err) = res {
        eprintln!("Error: {:?}", err);
    }

    Ok(())
}

#[cfg(not(test))]
fn open_url_in_browser(url: &str) {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd")
        .args(["/C", "start", "", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    #[cfg(target_os = "macos")]
    let _ = Command::new("open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(test)]
fn open_url_in_browser(_url: &str) {}

fn run_event_loop<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
) -> io::Result<()> {
    let tick_rate = Duration::from_millis(100);
    let mut last_tick = Instant::now();

    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            match event::read()? {
                Event::Key(key) => {
                    if key.kind == KeyEventKind::Press {
                        handle_key_event(app, key.code, key.modifiers);
                    }
                }
                Event::Mouse(mouse) => {
                    if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                        for (lx, ly, lw, url) in &app.clickable_links {
                            if mouse.row == *ly
                                && mouse.column >= *lx
                                && mouse.column < lx.saturating_add(*lw)
                            {
                                let target = url.clone();
                                if target == "dropbox://oauth" {
                                    if let Some(auth_url) = app.start_dropbox_oauth() {
                                        open_url_in_browser(&auth_url);
                                    }
                                } else if target == "dropbox://sync" {
                                    app.sync_now_from_settings();
                                } else if target == "dropbox://clear" {
                                    app.clear_dropbox_tokens();
                                } else {
                                    open_url_in_browser(&target);
                                    app.status_message = format!("Opened {}", target);
                                    app.alert_until =
                                        Some(Instant::now() + Duration::from_secs(3));
                                }
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if last_tick.elapsed() >= tick_rate {
            let elapsed = last_tick.elapsed();
            last_tick = Instant::now();
            app.on_tick(elapsed);
        }

        if app.should_quit {
            return Ok(());
        }
    }
}

fn handle_key_event(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    match app.screen {
        Screen::Home => match code {
            KeyCode::Char('q') | KeyCode::Char('Q') => app.should_quit = true,
            KeyCode::Char('n') | KeyCode::Char('N') => {
                app.alert_until = None;
                app.open_new_match_form();
            }
            KeyCode::Char('b') | KeyCode::Char('B') if !app.matches.is_empty() => {
                app.alert_until = None;
                app.open_boxrec_editor();
            }
            KeyCode::Char('s') | KeyCode::Char('S') => {
                app.alert_until = None;
                app.open_settings();
            }
            KeyCode::Char('?') => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                app.toggle_guide();
            }
            KeyCode::Char('u') | KeyCode::Char('U') if app.is_update_available().is_some() => {
                app.confirm_delete_id = None;
                open_url_in_browser(RELEASES_URL);
                app.status_message = format!("Opened {}", RELEASES_URL);
                app.alert_until = Some(Instant::now() + Duration::from_secs(3));
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                if app.selected_match_idx > 0 {
                    app.selected_match_idx -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                if app.selected_match_idx + 1 < app.matches.len() {
                    app.selected_match_idx += 1;
                }
            }
            KeyCode::PageUp => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                app.selected_match_idx = app.selected_match_idx.saturating_sub(10);
            }
            KeyCode::PageDown => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                if !app.matches.is_empty() {
                    app.selected_match_idx =
                        (app.selected_match_idx + 10).min(app.matches.len() - 1);
                }
            }
            KeyCode::Home => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                app.selected_match_idx = 0;
            }
            KeyCode::End => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                if !app.matches.is_empty() {
                    app.selected_match_idx = app.matches.len() - 1;
                }
            }
            KeyCode::Enter | KeyCode::Char('o') | KeyCode::Char('O') => {
                app.confirm_delete_id = None;
                app.alert_until = None;
                if let Some(m) = app.matches.get(app.selected_match_idx).cloned() {
                    app.start_scoring_match(m);
                }
            }
            KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Delete
                if !app.matches.is_empty() =>
            {
                app.request_delete_selected_match();
            }
            KeyCode::Char('y') | KeyCode::Char('Y') if app.confirm_delete_id.is_some() => {
                app.request_delete_selected_match();
            }
            KeyCode::Esc if app.confirm_delete_id.is_some() => {
                app.confirm_delete_id = None;
                app.status_message = "Cancelled match deletion.".to_string();
            }
            KeyCode::Esc if app.show_guide => {
                app.dismiss_guide();
            }
            _ => {
                app.alert_until = None;
                if app.confirm_delete_id.is_some() {
                    app.confirm_delete_id = None;
                    app.status_message = "Cancelled match deletion.".to_string();
                }
            }
        },
        Screen::NewMatch => {
            if app.boxrec_search_open {
                match code {
                    KeyCode::Esc => {
                        app.close_boxrec_search();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if app.boxrec_search_idx > 0 {
                            app.boxrec_search_idx -= 1;
                        }
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if app.boxrec_search_idx + 1 < app.boxrec_search_results.len() {
                            app.boxrec_search_idx += 1;
                        }
                    }
                    KeyCode::Enter => {
                        app.apply_selected_boxrec_fighter();
                    }
                    _ => {}
                }
                return;
            }

            if modifiers.contains(KeyModifiers::CONTROL) {
                if matches!(code, KeyCode::Char('f') | KeyCode::Char('F')) {
                    if matches!(app.form_field, FormField::FighterA | FormField::FighterB) {
                        app.start_new_match_boxrec_search();
                    }
                    return;
                }
            }

            match code {
                KeyCode::Esc => {
                    app.close_boxrec_search();
                    app.modal_error = None;
                    app.screen = Screen::Home;
                    app.status_message = "Cancelled new match creation.".to_string();
                }
                KeyCode::Tab | KeyCode::Down => {
                    app.modal_error = None;
                    app.form_field = app.form_field.next();
                }
                KeyCode::BackTab | KeyCode::Up => {
                    app.modal_error = None;
                    app.form_field = app.form_field.prev();
                }
                KeyCode::Enter => {
                    app.handle_new_match_enter();
                }
                KeyCode::Left if app.form_field == FormField::Date => {
                    app.modal_error = None;
                    app.step_input_date_days(-1);
                }
                KeyCode::Right if app.form_field == FormField::Date => {
                    app.modal_error = None;
                    app.step_input_date_days(1);
                }
                KeyCode::Left if app.form_field == FormField::Rounds => {
                    app.modal_error = None;
                    if app.input_rounds > 1 {
                        app.input_rounds -= 1;
                    }
                }
                KeyCode::Right if app.form_field == FormField::Rounds => {
                    app.modal_error = None;
                    if app.input_rounds < 15 {
                        app.input_rounds += 1;
                    }
                }
                KeyCode::Backspace => {
                    app.modal_error = None;
                    match app.form_field {
                        FormField::FighterA => {
                            app.input_fighter_a.pop();
                            app.input_new_boxrec_a = None;
                        }
                        FormField::FighterB => {
                            app.input_fighter_b.pop();
                            app.input_new_boxrec_b = None;
                        }
                        FormField::Date | FormField::Rounds => {}
                    }
                }
                KeyCode::Char(c) if !modifiers.contains(KeyModifiers::CONTROL) => {
                    app.modal_error = None;
                    match app.form_field {
                        FormField::FighterA => {
                            app.input_fighter_a.push(c);
                            app.input_new_boxrec_a = None;
                        }
                        FormField::FighterB => {
                            app.input_fighter_b.push(c);
                            app.input_new_boxrec_b = None;
                        }
                        FormField::Date => match c {
                            '[' => app.step_input_date_months(-1),
                            ']' => app.step_input_date_months(1),
                            '-' => app.step_input_date_years(-1),
                            '+' | '=' => app.step_input_date_years(1),
                            't' | 'T' => app.reset_input_date_today(),
                            _ => {}
                        },
                        FormField::Rounds => {
                            if c == '+' && app.input_rounds < 15 {
                                app.input_rounds += 1;
                            } else if c == '-' && app.input_rounds > 1 {
                                app.input_rounds -= 1;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Screen::EditBoxRec => match code {
            KeyCode::Esc => {
                app.modal_error = None;
                app.screen = app.previous_screen;
                app.status_message = "Cancelled BoxRec ID update.".to_string();
            }
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                app.modal_error = None;
                app.boxrec_side = match app.boxrec_side {
                    FighterSide::FighterA => FighterSide::FighterB,
                    FighterSide::FighterB => FighterSide::FighterA,
                };
            }
            KeyCode::Enter => {
                app.submit_boxrec_ids();
            }
            KeyCode::Backspace => {
                app.modal_error = None;
                match app.boxrec_side {
                    FighterSide::FighterA => {
                        app.input_boxrec_a.pop();
                    }
                    FighterSide::FighterB => {
                        app.input_boxrec_b.pop();
                    }
                }
            }
            KeyCode::Char('o') | KeyCode::Char('O') => {
                if let Some(url) = app.active_boxrec_profile_url() {
                    open_url_in_browser(&url);
                    app.modal_error = Some(format!("Opened {}", url));
                }
            }
            KeyCode::Char(c) if c.is_ascii_digit() => {
                app.modal_error = None;
                match app.boxrec_side {
                    FighterSide::FighterA => app.input_boxrec_a.push(c),
                    FighterSide::FighterB => app.input_boxrec_b.push(c),
                }
            }
            _ => {}
        },
        Screen::FinishMatch => match code {
            KeyCode::Esc => {
                app.modal_error = None;
                app.screen = app.previous_screen;
                app.status_message = "Cancelled stoppage / finish.".to_string();
            }
            KeyCode::Tab | KeyCode::Down => {
                app.finish_field = app.finish_field.next();
            }
            KeyCode::BackTab | KeyCode::Up => {
                app.finish_field = app.finish_field.prev();
            }
            KeyCode::Left => match app.finish_field {
                FinishField::Method => app.finish_method = app.finish_method.prev(),
                FinishField::Winner => app.cycle_finish_winner_prev(),
                FinishField::Round => {
                    if app.finish_round > 1 {
                        app.finish_round -= 1;
                    }
                }
            },
            KeyCode::Right => match app.finish_field {
                FinishField::Method => app.finish_method = app.finish_method.next(),
                FinishField::Winner => app.cycle_finish_winner_next(),
                FinishField::Round => {
                    if app.finish_round < app.finish_max_rounds {
                        app.finish_round += 1;
                    }
                }
            },
            KeyCode::Char(' ') => match app.finish_field {
                FinishField::Method => app.finish_method = app.finish_method.next(),
                FinishField::Winner => app.cycle_finish_winner_next(),
                FinishField::Round => {
                    if app.finish_round < app.finish_max_rounds {
                        app.finish_round += 1;
                    } else {
                        app.finish_round = 1;
                    }
                }
            },
            // Instant Winner hotkeys (1 = Fighter 1, 2 = Fighter 2, 0 = Draw)
            KeyCode::Char('1') => {
                app.finish_winner = Some(FighterSide::FighterA);
                app.finish_field = FinishField::Winner;
            }
            KeyCode::Char('2') => {
                app.finish_winner = Some(FighterSide::FighterB);
                app.finish_field = FinishField::Winner;
            }
            KeyCode::Char('0') => {
                app.finish_winner = None;
                app.finish_field = FinishField::Winner;
            }
            // Instant Method hotkeys (T = TKO, K = KO, R = RTD, Q = DQ, D = Decision/TD)
            KeyCode::Char('t') | KeyCode::Char('T') => {
                app.finish_method = FinishMethod::Tko;
                app.finish_field = FinishField::Method;
            }
            KeyCode::Char('k') | KeyCode::Char('K') => {
                app.finish_method = FinishMethod::Ko;
                app.finish_field = FinishField::Method;
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                app.finish_method = FinishMethod::Rtd;
                app.finish_field = FinishField::Method;
            }
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                app.finish_method = FinishMethod::Dq;
                app.finish_field = FinishField::Method;
            }
            KeyCode::Char('d') | KeyCode::Char('D') => {
                app.finish_method = if app.finish_method == FinishMethod::Decision {
                    FinishMethod::Td
                } else {
                    FinishMethod::Decision
                };
                app.finish_field = FinishField::Method;
            }
            // Instant Round hotkeys (- / +)
            KeyCode::Char('-') | KeyCode::Char('[') => {
                if app.finish_round > 1 {
                    app.finish_round -= 1;
                }
                app.finish_field = FinishField::Round;
            }
            KeyCode::Char('+') | KeyCode::Char('=') | KeyCode::Char(']') => {
                if app.finish_round < app.finish_max_rounds {
                    app.finish_round += 1;
                }
                app.finish_field = FinishField::Round;
            }
            KeyCode::Enter => {
                app.submit_finish_match();
            }
            _ => {}
        },
        Screen::Scoring => match code {
            KeyCode::Esc => {
                app.screen = Screen::Home;
                app.alert_until = None;
                app.reload_matches();
                app.status_message = "Returned to match list.".to_string();
            }

            // Deduct point from Fighter A
            KeyCode::Char('1') | KeyCode::Left => {
                app.deduct_point(FighterSide::FighterA);
            }
            // Restore point to Fighter A
            KeyCode::Char('!') | KeyCode::Char('w') | KeyCode::Char('W') => {
                app.restore_point(FighterSide::FighterA);
            }

            // Deduct point from Fighter B
            KeyCode::Char('2') | KeyCode::Right => {
                app.deduct_point(FighterSide::FighterB);
            }
            // Restore point to Fighter B
            KeyCode::Char('@') | KeyCode::Char('e') | KeyCode::Char('E') => {
                app.restore_point(FighterSide::FighterB);
            }

            // Lock round in
            KeyCode::Enter | KeyCode::Char(' ') => {
                app.lock_current_round();
            }

            // Scroll scorecard table
            KeyCode::Up | KeyCode::Char('k') => {
                app.scroll_scorecard_up(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.scroll_scorecard_down(1);
            }
            KeyCode::PageUp => {
                app.scroll_scorecard_up(5);
            }
            KeyCode::PageDown => {
                app.scroll_scorecard_down(5);
            }
            KeyCode::Home => {
                app.scroll_scorecard_top();
            }
            KeyCode::End => {
                app.scroll_scorecard_bottom();
            }

            // Undo last locked round (or step back to Walkout)
            KeyCode::Char('u') | KeyCode::Char('U') => {
                app.undo_last_locked_round();
            }

            // Jump directly to Pre-Fight Walkout scoring
            KeyCode::Char('0') => {
                app.open_walkout_stage();
            }

            // Open BoxRec ID editor / profile launcher
            KeyCode::Char('b') | KeyCode::Char('B') => {
                app.open_boxrec_editor();
            }

            // Record Stoppage or Decision (single canonical entry point)
            KeyCode::Char('f') | KeyCode::Char('F') => {
                app.open_finish_match_modal();
            }

            // Timer controls
            KeyCode::Char('p') | KeyCode::Char('P') => {
                if let Some(ref mut timer) = app.timer {
                    timer.toggle_pause();
                    app.status_message = if timer.paused {
                        "Timer paused.".to_string()
                    } else {
                        "Timer resumed.".to_string()
                    };
                }
            }
            KeyCode::Char('t') | KeyCode::Char('T') => {
                app.skip_timer_phase();
            }
            _ => {}
        },
        Screen::Settings => {
            if modifiers.contains(KeyModifiers::CONTROL) {
                match code {
                    KeyCode::Char('o') | KeyCode::Char('O') => {
                        if let Some(url) = app.start_dropbox_oauth() {
                            open_url_in_browser(&url);
                        }
                        return;
                    }
                    KeyCode::Char('r') | KeyCode::Char('R') => {
                        app.sync_now_from_settings();
                        return;
                    }
                    _ => {}
                }
            }

            match code {
                KeyCode::Esc => {
                    app.modal_error = None;
                    app.screen = Screen::Home;
                    app.status_message = "Closed settings.".to_string();
                }
                KeyCode::Tab | KeyCode::Down => {
                    app.modal_error = None;
                    app.settings_field = app.settings_field.next();
                }
                KeyCode::BackTab | KeyCode::Up => {
                    app.modal_error = None;
                    app.settings_field = app.settings_field.prev();
                }
                KeyCode::Left => match app.settings_field {
                    SettingsField::DropboxEnabled => {
                        app.modal_error = None;
                        app.input_dropbox_enabled = !app.input_dropbox_enabled;
                    }
                    SettingsField::Actions => {
                        app.modal_error = None;
                        app.settings_action = app.settings_action.prev();
                    }
                    _ => {}
                },
                KeyCode::Right => match app.settings_field {
                    SettingsField::DropboxEnabled => {
                        app.modal_error = None;
                        app.input_dropbox_enabled = !app.input_dropbox_enabled;
                    }
                    SettingsField::Actions => {
                        app.modal_error = None;
                        app.settings_action = app.settings_action.next();
                    }
                    _ => {}
                },
                KeyCode::Char(' ') => match app.settings_field {
                    SettingsField::DropboxEnabled => {
                        app.modal_error = None;
                        app.input_dropbox_enabled = !app.input_dropbox_enabled;
                    }
                    SettingsField::Actions => trigger_settings_action(app),
                    SettingsField::AppKey => {
                        app.modal_error = None;
                        app.input_dropbox_app_key.push(' ');
                    }
                    SettingsField::AuthCodeOrToken => {
                        app.modal_error = None;
                        app.input_dropbox_token.push(' ');
                    }
                    SettingsField::RemotePath => {
                        app.modal_error = None;
                        app.input_dropbox_remote_path.push(' ');
                    }
                },
                KeyCode::Enter => {
                    if app.settings_field == SettingsField::Actions {
                        trigger_settings_action(app);
                    } else {
                        app.submit_settings();
                    }
                }
                KeyCode::Delete
                    if app.settings_field == SettingsField::AuthCodeOrToken
                        && app.input_dropbox_token.is_empty() =>
                {
                    app.clear_dropbox_tokens();
                }
                KeyCode::Backspace => {
                    app.modal_error = None;
                    match app.settings_field {
                        SettingsField::DropboxEnabled | SettingsField::Actions => {}
                        SettingsField::AppKey => {
                            app.input_dropbox_app_key.pop();
                        }
                        SettingsField::AuthCodeOrToken => {
                            app.input_dropbox_token.pop();
                        }
                        SettingsField::RemotePath => {
                            app.input_dropbox_remote_path.pop();
                        }
                    }
                }
                KeyCode::Char(c) => {
                    app.modal_error = None;
                    match app.settings_field {
                        SettingsField::DropboxEnabled | SettingsField::Actions => {}
                        SettingsField::AppKey => app.input_dropbox_app_key.push(c),
                        SettingsField::AuthCodeOrToken => app.input_dropbox_token.push(c),
                        SettingsField::RemotePath => app.input_dropbox_remote_path.push(c),
                    }
                }
                _ => {}
            }
        }
    }
}

fn trigger_settings_action(app: &mut App) {
    match app.settings_action {
        SettingsAction::Authorize => {
            if let Some(url) = app.start_dropbox_oauth() {
                open_url_in_browser(&url);
            }
        }
        SettingsAction::SyncNow => {
            app.sync_now_from_settings();
        }
        SettingsAction::ClearToken => {
            app.clear_dropbox_tokens();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boxing_core::BoxingMatch;
    use chrono::NaiveDate;

    fn test_app() -> App {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_main_test.json"));
        let service = ScoringService::new(repo);
        App::new(service)
    }

    #[test]
    fn test_cli_arg_parsing() {
        assert_eq!(
            parse_cli_args(&[]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("matches.json"),
                is_test_mode: false,
            }
        );
        assert_eq!(
            parse_cli_args(&["--test".into()]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("matches.test.json"),
                is_test_mode: true,
            }
        );
        assert_eq!(
            parse_cli_args(&["-t".into()]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("matches.test.json"),
                is_test_mode: true,
            }
        );
        assert_eq!(
            parse_cli_args(&["matches.test.json".into()]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("matches.test.json"),
                is_test_mode: true,
            }
        );
        assert_eq!(
            parse_cli_args(&["--file".into(), "custom.json".into()]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("custom.json"),
                is_test_mode: false,
            }
        );
        assert_eq!(
            parse_cli_args(&["-f".into(), "short.json".into()]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("short.json"),
                is_test_mode: false,
            }
        );
        assert_eq!(
            parse_cli_args(&["direct.json".into()]).unwrap(),
            CliAction::Run {
                path: PathBuf::from("direct.json"),
                is_test_mode: false,
            }
        );
        assert_eq!(
            parse_cli_args(&["--help".into()]).unwrap(),
            CliAction::PrintHelp
        );
        assert_eq!(
            parse_cli_args(&["-V".into()]).unwrap(),
            CliAction::PrintVersion
        );
        assert!(parse_cli_args(&["--file".into()]).is_err());
        assert!(parse_cli_args(&["--db".into(), "old.json".into()]).is_err());
        assert!(parse_cli_args(&["--typo".into()]).is_err());
    }

    #[test]
    fn test_home_empty_state_has_single_create_entry_and_update_key() {
        let mut app = test_app();
        assert!(app.matches.is_empty());

        // Enter and 'o' must not duplicate 'n' on empty list
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::Home);
        handle_key_event(&mut app, KeyCode::Char('o'), KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::Home);
        handle_key_event(&mut app, KeyCode::Char('b'), KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::Home);

        // 'u' opens release update when an update is available
        app.latest_release_version = Some("v99.0.0".to_string());
        handle_key_event(&mut app, KeyCode::Char('u'), KeyModifiers::NONE);
        assert!(app.status_message.contains(RELEASES_URL));
        assert!(app.is_alert_active());

        // 'n' opens New Match modal
        handle_key_event(&mut app, KeyCode::Char('n'), KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::NewMatch);
    }

    #[test]
    fn test_new_match_smart_enter_and_inline_validation() {
        let mut app = test_app();
        app.open_new_match_form();

        // Enter on empty Fighter 1 shows inline error instead of silently failing
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::NewMatch);
        assert_eq!(app.form_field, FormField::FighterA);
        assert!(app.modal_error.is_some());

        // Typing Fighter 1 and pressing Enter advances to Fighter 2
        app.input_fighter_a = "Usyk".to_string();
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::NewMatch);
        assert_eq!(app.form_field, FormField::FighterB);
        assert!(app.modal_error.is_none());

        // Pressing Enter on empty Fighter 2 shows inline error on Fighter B
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.form_field, FormField::FighterB);
        assert!(app.modal_error.is_some());
    }

    #[test]
    fn test_finish_match_keys_no_collision_and_space_cycles() {
        let mut app = test_app();
        let m = BoxingMatch::new("Usyk", "Fury", NaiveDate::from_ymd_opt(2024, 5, 18).unwrap());
        app.start_scoring_match(m);
        app.open_finish_match_modal();
        assert_eq!(app.screen, Screen::FinishMatch);
        assert_eq!(app.finish_method, FinishMethod::Tko);

        // 'j' does not move field (vim keys removed so 'k' doesn't collide)
        handle_key_event(&mut app, KeyCode::Char('j'), KeyModifiers::NONE);
        assert_eq!(app.finish_field, FinishField::Method);

        // 'k' selects KO cleanly
        handle_key_event(&mut app, KeyCode::Char('k'), KeyModifiers::NONE);
        assert_eq!(app.finish_method, FinishMethod::Ko);

        // Space cycles method rather than submitting the fight
        handle_key_event(&mut app, KeyCode::Char(' '), KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::FinishMatch);
        assert_eq!(app.finish_method, FinishMethod::Dq);
    }

    #[test]
    fn test_scoring_consolidated_keys_and_scorecard_scroll() {
        let mut app = test_app();
        let mut m =
            BoxingMatch::new("Usyk", "Fury", NaiveDate::from_ymd_opt(2024, 5, 18).unwrap());
        m.lock_round(); // walkout
        for _ in 0..8 {
            m.lock_round();
        }
        app.start_scoring_match(m);

        // Duplicate/unsafe keys 'q', 's', 'x', 'r' do not quit or open Finish
        for ch in ['q', 's', 'x', 'r'] {
            handle_key_event(&mut app, KeyCode::Char(ch), KeyModifiers::NONE);
            assert!(!app.should_quit);
            assert_eq!(app.screen, Screen::Scoring);
        }

        // Up/k scrolls scorecard up from bottom; End resets to auto-follow
        assert_eq!(app.scorecard_scroll, None);
        handle_key_event(&mut app, KeyCode::Up, KeyModifiers::NONE);
        assert!(app.scorecard_scroll.is_some());
        handle_key_event(&mut app, KeyCode::End, KeyModifiers::NONE);
        assert_eq!(app.scorecard_scroll, None);

        // Only 'f' opens Finish Match
        handle_key_event(&mut app, KeyCode::Char('f'), KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::FinishMatch);
    }

    #[test]
    fn test_edit_boxrec_digits_only_and_keyboard_open() {
        let mut app = test_app();
        let m = BoxingMatch::new("Usyk", "Fury", NaiveDate::from_ymd_opt(2024, 5, 18).unwrap());
        app.matches.push(m);
        app.open_boxrec_editor();
        assert_eq!(app.screen, Screen::EditBoxRec);

        // 'o' with empty ID displays inline error
        handle_key_event(&mut app, KeyCode::Char('o'), KeyModifiers::NONE);
        assert!(app
            .modal_error
            .as_deref()
            .unwrap_or("")
            .contains("Enter a BoxRec ID first"));

        // Letters are ignored; digits are accepted
        handle_key_event(&mut app, KeyCode::Char('a'), KeyModifiers::NONE);
        handle_key_event(&mut app, KeyCode::Char('6'), KeyModifiers::NONE);
        handle_key_event(&mut app, KeyCode::Char('5'), KeyModifiers::NONE);
        assert_eq!(app.input_boxrec_a, "65");

        // 'o' with ID opens BoxRec profile URL
        handle_key_event(&mut app, KeyCode::Char('o'), KeyModifiers::NONE);
        assert!(app
            .modal_error
            .as_deref()
            .unwrap_or("")
            .contains("https://boxrec.com/en/box-pro/65"));
    }

    #[test]
    fn test_settings_actions_keyboard_navigation_and_clear_token() {
        let mut app = test_app();
        app.settings.dropbox.access_token = Some("secret_tok".to_string());
        app.settings.dropbox.refresh_token = Some("secret_ref".to_string());
        app.open_settings();

        // Tab through to Actions row
        app.settings_field = SettingsField::Actions;
        assert_eq!(app.settings_action, SettingsAction::Authorize);

        // Pressing Enter on Authorize without App Key shows inline error and focuses AppKey
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.settings_field, SettingsField::AppKey);
        assert!(app
            .modal_error
            .as_deref()
            .unwrap_or("")
            .contains("Dropbox App Key"));

        // Move to Actions -> Clear Token and press Enter
        app.settings_field = SettingsField::Actions;
        handle_key_event(&mut app, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(app.settings_action, SettingsAction::SyncNow);
        handle_key_event(&mut app, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(app.settings_action, SettingsAction::ClearToken);
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(app.settings.dropbox.access_token.is_none());
        assert!(app.settings.dropbox.refresh_token.is_none());
        assert!(app
            .modal_error
            .as_deref()
            .unwrap_or("")
            .contains("cleared"));
    }

    #[test]
    fn test_reload_matches_preserves_selected_match_by_id_when_newer_match_arrives() {
        let dir = std::env::temp_dir().join(format!("boxing-reload-sel-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);

        let match_a = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        let match_b = BoxingMatch::new(
            "Anthony Joshua",
            "Francis Ngannou",
            NaiveDate::from_ymd_opt(2024, 3, 8).unwrap(),
        );
        repo.save_all(&[match_a.clone(), match_b.clone()])
            .expect("seed matches");

        let service = ScoringService::new(repo.clone());
        let mut app = App::new(service);
        assert_eq!(app.selected_match_idx, 0);
        assert_eq!(app.matches[app.selected_match_idx].id, match_a.id);

        // Simulate background sync pulling a newer match above the user's current selection
        let match_c_newer = BoxingMatch::new(
            "Daniel Dubois",
            "Fabio Wardley",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        repo.save_all(&[match_c_newer, match_a.clone(), match_b])
            .expect("update matches");

        app.reload_matches();
        let selected_id = app.matches[app.selected_match_idx].id;
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(
            selected_id, match_a.id,
            "reload_matches must keep the previously selected match highlighted"
        );
    }

    #[test]
    fn test_test_mode_never_loads_production_settings_or_syncs_dropbox() {
        assert!(is_test_dataset_path(Path::new("matches.test.json")));
        assert!(is_test_dataset_path(Path::new("/tmp/dir/matches.test.json")));
        assert!(!is_test_dataset_path(Path::new("matches.json")));

        let mut app = test_app();
        app.settings.dropbox.enabled = true;
        app.settings.dropbox.access_token = Some("live_prod_token".to_string());
        app.disable_dropbox_sync_for_test();

        assert!(app.dropbox_sync_disabled_for_test);
        assert!(app.settings_repo.is_none());
        assert_eq!(app.sync_status, "Disabled (--test)");

        // Even if someone re-enables the flag in memory, sync triggers must stay blocked
        app.settings.dropbox.enabled = true;
        app.spawn_dropbox_sync_if_active();
        assert!(!app.sync_in_flight);
        assert!(app.dropbox_event_rx.is_none());

        app.open_settings();
        app.sync_now_from_settings();
        assert!(!app.sync_in_flight);
        assert!(app.dropbox_event_rx.is_none());
        assert!(app
            .modal_error
            .as_deref()
            .unwrap_or("")
            .contains("--test"));
    }

    #[test]
    fn test_dropbox_sync_coalesces_in_flight_requests() {
        let mut app = test_app();
        app.settings.dropbox.enabled = true;
        app.settings.dropbox.access_token = Some("tok_123".to_string());

        // Simulate an already-running sync with a live channel
        let (tx, rx) = std::sync::mpsc::channel();
        app.sync_in_flight = true;
        app.dropbox_event_rx = Some(rx);

        // Rapid local mutations must coalesce into sync_pending instead of spawning racing threads
        app.spawn_dropbox_sync_if_active();
        app.spawn_dropbox_sync_if_active();
        assert!(app.sync_in_flight);
        assert!(app.sync_pending);

        // Original sender must still be connected (receiver was NOT dropped/overwritten)
        assert!(tx
            .send(app::DropboxBgEvent::Error("simulated".to_string()))
            .is_ok());
    }

    #[test]
    fn test_apply_sync_outcome_preserves_newer_local_edits_made_during_flight() {
        let dir = std::env::temp_dir().join(format!("boxing-sync-merge-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);

        // Initial match locked through Round 1 (snapshot captured when background sync started)
        let mut match_at_t0 = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        match_at_t0.lock_round(); // walkout
        match_at_t0.lock_round(); // R1
        repo.save_all(&[match_at_t0.clone()]).expect("seed");

        let service = ScoringService::new(repo.clone());
        let mut app = App::new(service);
        app.start_scoring_match(match_at_t0.clone());

        // While sync is in flight, user scores & locks Round 2 locally
        app.deduct_point(FighterSide::FighterB);
        app.lock_current_round(); // locks R2 (10-9)
        assert_eq!(app.current_match.as_ref().unwrap().locked_rounds.len(), 2);

        // Stale background sync finishes containing t0 Round 1 + a new remote match
        let remote_only = BoxingMatch::new(
            "Daniel Dubois",
            "Fabio Wardley",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        let stale_outcome = boxing_core::SyncOutcome {
            matches: vec![remote_only.clone(), match_at_t0],
            local_updated: true,
            remote_updated: false,
            token_refreshed: false,
        };

        app.apply_sync_outcome(stale_outcome, false);

        // Local Round 2 must NOT be clobbered, remote match MUST be merged in, and follow-up push scheduled
        let saved_usyk = app
            .matches
            .iter()
            .find(|m| m.fighter_a == "Oleksandr Usyk")
            .expect("Usyk match present");
        assert_eq!(
            saved_usyk.locked_rounds.len(),
            2,
            "Newer local Round 2 edit must survive stale sync outcome"
        );
        assert_eq!(app.current_match.as_ref().unwrap().locked_rounds.len(), 2);
        assert!(app.matches.iter().any(|m| m.id == remote_only.id));
        assert!(
            app.sync_pending,
            "Follow-up sync must be scheduled to upload local Round 2"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_direct_access_token_clears_stale_refresh_token() {
        let mut app = test_app();
        app.settings.dropbox.app_key = "old_app_key".to_string();
        app.settings.dropbox.refresh_token = Some("old_refresh_token".to_string());
        app.open_settings();

        // Enter a direct access token (without initiating a PKCE OAuth session)
        app.input_dropbox_token = "direct_access_token_new".to_string();
        let oauth = app.apply_settings_form_to_settings();

        assert!(oauth.is_none());
        assert_eq!(
            app.settings.dropbox.access_token.as_deref(),
            Some("direct_access_token_new")
        );
        assert!(
            app.settings.dropbox.refresh_token.is_none(),
            "Direct access token must clear stale OAuth refresh_token"
        );
        assert!(app.input_dropbox_token.is_empty());
    }

    #[test]
    fn test_settings_sync_now_applies_unsaved_form_inputs() {
        let mut app = test_app();
        app.open_settings();
        app.input_dropbox_enabled = true;
        app.input_dropbox_app_key = "unsaved_key_42".to_string();
        app.input_dropbox_token = "unsaved_direct_tok".to_string();
        app.input_dropbox_remote_path = "custom/scorecards.json".to_string();

        // Mark sync_in_flight so sync_now_from_settings coalesces without touching live network
        app.sync_in_flight = true;
        app.sync_now_from_settings();

        assert_eq!(app.settings.dropbox.app_key, "unsaved_key_42");
        assert_eq!(
            app.settings.dropbox.access_token.as_deref(),
            Some("unsaved_direct_tok")
        );
        assert_eq!(app.settings.dropbox.remote_path, "/custom/scorecards.json");
        assert!(app.sync_pending);
    }

    #[test]
    fn test_structured_date_picker_steps_day_month_year_and_today_issue_22() {
        let dir = std::env::temp_dir().join(format!("boxing-date-pick-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        app.open_new_match_form();
        app.input_fighter_a = "Oleksandr Usyk".to_string();
        app.input_fighter_b = "Tyson Fury".to_string();
        app.form_field = FormField::Date;
        app.input_date = NaiveDate::from_ymd_opt(2025, 1, 31).unwrap();

        // Backspace must not corrupt/clear the structured date
        handle_key_event(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(app.input_date, NaiveDate::from_ymd_opt(2025, 1, 31).unwrap());

        // Step +1 month clamps Jan 31 -> Feb 28 safely
        handle_key_event(&mut app, KeyCode::Char(']'), KeyModifiers::NONE);
        assert_eq!(app.input_date, NaiveDate::from_ymd_opt(2025, 2, 28).unwrap());

        // Step -1 day, then +1 day
        handle_key_event(&mut app, KeyCode::Left, KeyModifiers::NONE);
        assert_eq!(app.input_date, NaiveDate::from_ymd_opt(2025, 2, 27).unwrap());
        handle_key_event(&mut app, KeyCode::Right, KeyModifiers::NONE);
        assert_eq!(app.input_date, NaiveDate::from_ymd_opt(2025, 2, 28).unwrap());

        // Step -1 year
        handle_key_event(&mut app, KeyCode::Char('-'), KeyModifiers::NONE);
        assert_eq!(app.input_date, NaiveDate::from_ymd_opt(2024, 2, 28).unwrap());

        // Submit creates match with exact picked date
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::Scoring);
        assert_eq!(
            app.current_match.as_ref().unwrap().date,
            NaiveDate::from_ymd_opt(2024, 2, 28).unwrap()
        );

        // 't' resets to today
        app.open_new_match_form();
        app.form_field = FormField::Date;
        app.input_date = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
        handle_key_event(&mut app, KeyCode::Char('t'), KeyModifiers::NONE);
        assert_eq!(app.input_date, chrono::Local::now().date_naive());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_first_boot_zx_spectrum_guide_shows_once_and_persists_dismissal_issue_24() {
        let dir = std::env::temp_dir().join(format!("boxing-guide-boot-{}", uuid::Uuid::new_v4()));
        let settings_path = dir.join("settings.json");

        // 1. Fresh first boot (no settings.json): guide auto-opens
        let mut app1 = test_app();
        app1.load_settings(JsonSettingsRepository::new(&settings_path));
        assert!(app1.show_guide, "First boot must display the Quick Guide side buddy");

        // 2. Pressing Esc hides guide and persists welcome_dismissed = true
        handle_key_event(&mut app1, KeyCode::Esc, KeyModifiers::NONE);
        assert!(!app1.show_guide);
        assert!(app1.settings.welcome_dismissed);

        // 3. Subsequent boot does NOT auto-open guide
        let mut app2 = test_app();
        app2.load_settings(JsonSettingsRepository::new(&settings_path));
        assert!(!app2.show_guide, "Subsequent boots must keep guide hidden once dismissed");

        // 4. Pressing '?' toggles guide on and off on demand
        handle_key_event(&mut app2, KeyCode::Char('?'), KeyModifiers::NONE);
        assert!(app2.show_guide);
        handle_key_event(&mut app2, KeyCode::Char('?'), KeyModifiers::NONE);
        assert!(!app2.show_guide);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_direct_access_token_respects_disabled_toggle() {
        let mut app = test_app();
        app.open_settings();
        assert!(!app.input_dropbox_enabled);
        app.input_dropbox_app_key = "app_key_disabled_test".to_string();
        app.input_dropbox_token = "direct_token_while_disabled".to_string();

        app.submit_settings();

        assert_eq!(app.screen, Screen::Home);
        assert!(
            !app.settings.dropbox.enabled,
            "Entering a direct access token while Dropbox Sync is Disabled must not silently enable sync"
        );
        assert_eq!(
            app.settings.dropbox.access_token.as_deref(),
            Some("direct_token_while_disabled")
        );
        assert!(
            !app.sync_in_flight && app.dropbox_event_rx.is_none(),
            "Disabled sync must not fire an unsolicited outbound Dropbox request"
        );
    }

    #[test]
    fn test_round_auto_locks_when_break_completes_without_resetting_timer_issue_27() {
        let dir = std::env::temp_dir().join(format!("boxing-autolock-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let date = NaiveDate::from_ymd_opt(2025, 5, 18).unwrap();
        let created = app
            .service
            .create_match("Oleksandr Usyk", "Tyson Fury", date, 12)
            .expect("create match");
        app.start_scoring_match(created);

        // Lock Walkout -> opens Round 1 and starts the 3:00 clock
        app.lock_current_round();
        assert_eq!(
            app.current_match
                .as_ref()
                .unwrap()
                .active_round
                .as_ref()
                .unwrap()
                .round_number,
            1
        );

        // Score Round 1 (10-9 Usyk) and let Round 1 run to the end-of-round bell
        app.deduct_point(FighterSide::FighterB);
        app.on_tick(Duration::from_secs(180));
        assert!(matches!(
            app.timer.as_ref().unwrap().phase,
            boxing_core::TimerPhase::InBreak {
                after_round: 1,
                next_round: 2
            }
        ));
        // During the 1-minute break, Round 1 stays open so the user can still adjust the score
        assert_eq!(
            app.current_match
                .as_ref()
                .unwrap()
                .active_round
                .as_ref()
                .unwrap()
                .round_number,
            1
        );
        app.deduct_point(FighterSide::FighterB); // adjust to 10-8 during the break

        // When the 1-minute break ends (Round 2 bell), Round 1 auto-locks and Round 2 opens cleanly
        app.on_tick(Duration::from_secs(60));
        let m = app.current_match.as_ref().unwrap();
        assert_eq!(m.locked_rounds.len(), 1);
        assert_eq!(m.locked_rounds[0].round_number, 1);
        assert_eq!(m.locked_rounds[0].fighter_a_score, 10);
        assert_eq!(m.locked_rounds[0].fighter_b_score, 8);
        assert_eq!(m.active_round.as_ref().unwrap().round_number, 2);
        assert_eq!(
            app.timer.as_ref().unwrap().phase,
            boxing_core::TimerPhase::InRound { round: 2 }
        );
        assert_eq!(app.timer.as_ref().unwrap().remaining, Duration::from_secs(180));

        // Verify persisted to disk
        let reloaded = app.service.list_matches().expect("reload");
        assert_eq!(reloaded[0].locked_rounds.len(), 1);
        assert_eq!(reloaded[0].locked_rounds[0].fighter_b_score, 8);

        // If the user already locked Round 2 manually during the break, Round 3's bell must NOT double-lock Round 3
        app.on_tick(Duration::from_secs(180)); // end of R2 -> InBreak { after_round: 2, next_round: 3 }
        app.lock_current_round(); // manual lock of R2 during break -> active_round is now R3
        assert_eq!(
            app.current_match
                .as_ref()
                .unwrap()
                .active_round
                .as_ref()
                .unwrap()
                .round_number,
            3
        );
        app.on_tick(Duration::from_secs(60)); // break finishes -> Round 3 bell
        assert_eq!(
            app.current_match.as_ref().unwrap().locked_rounds.len(),
            2,
            "Round 3 bell must not double-lock already-opened Round 3"
        );
        assert_eq!(
            app.current_match
                .as_ref()
                .unwrap()
                .active_round
                .as_ref()
                .unwrap()
                .round_number,
            3
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_manual_lock_round_never_resets_active_round_timer_issue_27() {
        let dir = std::env::temp_dir().join(format!("boxing-no-reset-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let date = NaiveDate::from_ymd_opt(2025, 5, 18).unwrap();
        let created = app
            .service
            .create_match("Naoya Inoue", "Luis Nery", date, 12)
            .expect("create match");
        app.start_scoring_match(created);

        // Lock Walkout -> Round 1 clock starts at 3:00
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        app.on_tick(Duration::from_secs(45));
        assert_eq!(
            app.timer.as_ref().unwrap().remaining,
            Duration::from_secs(135)
        );

        // Pressing [Enter] early during Round 1 must NOT reset the running clock back to 3:00
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.current_match.as_ref().unwrap().locked_rounds.len(), 1);
        assert_eq!(
            app.timer.as_ref().unwrap().phase,
            boxing_core::TimerPhase::InRound { round: 1 }
        );
        assert_eq!(
            app.timer.as_ref().unwrap().remaining,
            Duration::from_secs(135),
            "Manual [Enter] must never reset an active round timer"
        );

        // Advance into break (35s left) and manually lock Round 2 -> break timer must NOT reset either
        app.on_tick(Duration::from_secs(135)); // enters InBreak { after_round: 1, next_round: 2 }
        app.on_tick(Duration::from_secs(25)); // 35s left in break
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert!(matches!(
            app.timer.as_ref().unwrap().phase,
            boxing_core::TimerPhase::InBreak {
                after_round: 1,
                next_round: 2
            }
        ));
        assert_eq!(
            app.timer.as_ref().unwrap().remaining,
            Duration::from_secs(35),
            "Manual [Enter] during a break must preserve the break timer"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_skip_break_auto_locks_previous_round_issue_27() {
        let dir = std::env::temp_dir().join(format!("boxing-skip-break-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let date = NaiveDate::from_ymd_opt(2025, 5, 18).unwrap();
        let created = app
            .service
            .create_match("Canelo Alvarez", "Edgar Berlanga", date, 12)
            .expect("create match");
        app.start_scoring_match(created);

        app.lock_current_round(); // Walkout -> Round 1
        app.deduct_point(FighterSide::FighterB); // 10-9

        // First [T] skips Round 1 into Break — Round 1 stays open for final adjustments
        handle_key_event(&mut app, KeyCode::Char('t'), KeyModifiers::NONE);
        assert!(matches!(
            app.timer.as_ref().unwrap().phase,
            boxing_core::TimerPhase::InBreak {
                after_round: 1,
                next_round: 2
            }
        ));
        assert!(app.current_match.as_ref().unwrap().locked_rounds.is_empty());

        // Second [T] skips Break into Round 2 — Round 1 auto-locks cleanly
        handle_key_event(&mut app, KeyCode::Char('t'), KeyModifiers::NONE);
        let m = app.current_match.as_ref().unwrap();
        assert_eq!(m.locked_rounds.len(), 1);
        assert_eq!(m.locked_rounds[0].fighter_a_score, 10);
        assert_eq!(m.locked_rounds[0].fighter_b_score, 9);
        assert_eq!(m.active_round.as_ref().unwrap().round_number, 2);
        assert_eq!(
            app.timer.as_ref().unwrap().phase,
            boxing_core::TimerPhase::InRound { round: 2 }
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_new_match_boxrec_search_populates_full_name_and_id_issue_28() {
        let dir = std::env::temp_dir().join(format!("boxing-boxrec-search-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("matches.json");
        let repo = JsonMatchRepository::new(&db_path);
        let service = ScoringService::new(repo);

        // Seed one saved match with a BoxRec ID so local instant lookup can match Fighter 2 offline
        let seed_date = NaiveDate::from_ymd_opt(2024, 9, 21).unwrap();
        service
            .create_match_with_boxrec(
                "Anthony Joshua",
                "Daniel Dubois",
                Some("659461".to_string()),
                Some("787430".to_string()),
                seed_date,
                12,
            )
            .expect("seed match");

        let mut app = App::new(service);
        app.open_new_match_form();

        // Empty Fighter 1 search shows inline validation error without opening overlay
        handle_key_event(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
        assert!(!app.boxrec_search_open);
        assert!(app.modal_error.is_some());

        // Type partial name "usyk" and trigger Ctrl+F
        for ch in "usyk".chars() {
            handle_key_event(&mut app, KeyCode::Char(ch), KeyModifiers::NONE);
        }
        handle_key_event(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
        assert!(app.boxrec_search_open);
        assert_eq!(app.boxrec_search_side, FighterSide::FighterA);
        assert_eq!(app.boxrec_search_query, "usyk");

        // Deliver remote search results through background channel (offline)
        let (tx, rx) = std::sync::mpsc::channel();
        app.boxrec_search_rx = Some(rx);
        app.boxrec_search_loading = true;
        tx.send(app::BoxRecSearchBgEvent::Results {
            side: FighterSide::FighterA,
            query: "usyk".to_string(),
            fighters: vec![
                boxing_core::BoxRecFighter {
                    full_name: "Oleksandr Usyk".to_string(),
                    boxrec_id: "659772".to_string(),
                    description: Some("Ukrainian boxer".to_string()),
                },
                boxing_core::BoxRecFighter {
                    full_name: "Other Usyk".to_string(),
                    boxrec_id: "999999".to_string(),
                    description: None,
                },
            ],
        })
        .unwrap();
        app.on_tick(Duration::from_millis(50));

        assert!(!app.boxrec_search_loading);
        assert_eq!(app.boxrec_search_results.len(), 2);

        // Navigate down/up with j/k and select Oleksandr Usyk with Enter
        handle_key_event(&mut app, KeyCode::Char('j'), KeyModifiers::NONE);
        assert_eq!(app.boxrec_search_idx, 1);
        handle_key_event(&mut app, KeyCode::Char('k'), KeyModifiers::NONE);
        assert_eq!(app.boxrec_search_idx, 0);
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);

        assert!(!app.boxrec_search_open);
        assert_eq!(app.input_fighter_a, "Oleksandr Usyk");
        assert_eq!(app.input_new_boxrec_a.as_deref(), Some("659772"));
        assert_eq!(
            app.form_field,
            FormField::FighterB,
            "Selecting Fighter 1 when Fighter 2 is empty should advance to Fighter 2"
        );

        // Search Fighter 2 ("dubois") — finds saved match instantly offline
        for ch in "dubois".chars() {
            handle_key_event(&mut app, KeyCode::Char(ch), KeyModifiers::NONE);
        }
        handle_key_event(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
        assert!(app.boxrec_search_open);
        assert_eq!(app.boxrec_search_results.len(), 1);
        assert_eq!(app.boxrec_search_results[0].full_name, "Daniel Dubois");
        assert_eq!(app.boxrec_search_results[0].boxrec_id, "787430");

        // Error event from background search surfaces cleanly without clearing instant local match
        let (err_tx, err_rx) = std::sync::mpsc::channel();
        app.boxrec_search_rx = Some(err_rx);
        err_tx
            .send(app::BoxRecSearchBgEvent::Error {
                side: FighterSide::FighterB,
                query: "dubois".to_string(),
                message: "Offline mode".to_string(),
            })
            .unwrap();
        app.on_tick(Duration::from_millis(50));
        assert_eq!(app.boxrec_search_error.as_deref(), Some("Offline mode"));
        assert_eq!(app.boxrec_search_results.len(), 1);

        // Select Daniel Dubois and submit the match
        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.input_fighter_b, "Daniel Dubois");
        assert_eq!(app.input_new_boxrec_b.as_deref(), Some("787430"));

        handle_key_event(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(app.screen, Screen::Scoring);
        let created = app.current_match.as_ref().expect("created match");
        assert_eq!(created.fighter_a, "Oleksandr Usyk");
        assert_eq!(created.fighter_a_boxrec_id.as_deref(), Some("659772"));
        assert_eq!(created.fighter_b, "Daniel Dubois");
        assert_eq!(created.fighter_b_boxrec_id.as_deref(), Some("787430"));

        // Editing a fighter name manually after BoxRec selection must clear the stale BoxRec ID
        app.open_new_match_form();
        app.input_fighter_a = "Oleksandr Usyk".to_string();
        app.input_new_boxrec_a = Some("659772".to_string());
        handle_key_event(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert!(
            app.input_new_boxrec_a.is_none(),
            "Manually editing fighter name must clear previously linked BoxRec ID"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
