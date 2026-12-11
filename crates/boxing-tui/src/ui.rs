use crate::app::{
    App, FinishField, FormField, Screen, SettingsAction, SettingsField, APP_VERSION, RELEASES_URL,
};
use boxing_core::{fighter_last_name, FighterSide, TimerPhase};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Clear, Gauge, Paragraph, Row, Table, TableState},
    Frame,
};

const BOXREC_URL_PREFIX: &str = "https://boxrec.com/en/box-pro/";

fn boxrec_url(id: &str) -> String {
    format!("{}{}", BOXREC_URL_PREFIX, id.trim())
}

fn truncate_with_ellipsis(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Returns the visible trailing slice of `text` that fits inside `inner_width` (leaving 1 cell for the cursor
/// when scrolling) along with the cursor column offset.
fn visible_input_window(text: &str, inner_width: u16) -> (&str, u16) {
    if inner_width == 0 {
        return ("", 0);
    }
    let char_count = text.chars().count();
    let max_w = inner_width as usize;
    if char_count < max_w {
        (text, char_count as u16)
    } else {
        let keep = max_w.saturating_sub(1);
        let start_byte = text
            .char_indices()
            .rev()
            .nth(keep.saturating_sub(1))
            .map(|(idx, _)| idx)
            .unwrap_or(text.len());
        (&text[start_byte..], keep as u16)
    }
}

fn set_input_cursor_at(f: &mut Frame, box_area: Rect, offset: u16) {
    let max_w = box_area.width.saturating_sub(2);
    if max_w > 0 && box_area.height >= 3 {
        let clamped = offset.min(max_w.saturating_sub(1));
        f.set_cursor_position(Position::new(box_area.x + 1 + clamped, box_area.y + 1));
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    app.clickable_links.clear();
    match app.screen {
        Screen::Home => draw_home(f, app),
        Screen::NewMatch => {
            draw_home(f, app);
            app.clickable_links.clear();
            draw_new_match_modal(f, app);
        }
        Screen::Scoring => draw_scoring(f, app),
        Screen::EditBoxRec => {
            if app.previous_screen == Screen::Scoring {
                draw_scoring(f, app);
            } else {
                draw_home(f, app);
            }
            app.clickable_links.clear();
            draw_boxrec_modal(f, app);
        }
        Screen::FinishMatch => {
            if app.previous_screen == Screen::Scoring {
                draw_scoring(f, app);
            } else {
                draw_home(f, app);
            }
            app.clickable_links.clear();
            draw_finish_match_modal(f, app);
        }
        Screen::Settings => {
            draw_home(f, app);
            app.clickable_links.clear();
            draw_settings_modal(f, app);
        }
    }
}

fn draw_home(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .split(f.area());

    let top_block = Block::default().borders(Borders::ALL);
    let top_inner = top_block.inner(chunks[0]);
    f.render_widget(top_block, chunks[0]);

    let title = Paragraph::new(Line::from(vec![Span::styled(
        " 🥊 BOXING SCORECARD ",
        Style::default()
            .fg(Color::Black)
            .bg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )]))
    .alignment(Alignment::Center);
    f.render_widget(title, top_inner);

    if top_inner.height > 0 && top_inner.width > 0 {
        if app.settings.dropbox.enabled {
            let status_text = if app.dropbox_sync_disabled_for_test {
                "Off (--test)"
            } else {
                app.sync_status.as_str()
            };
            let max_left_w = top_inner.width.saturating_sub(24) / 2;
            if max_left_w > 2 {
                let raw_label = format!(" Dropbox: {} ", status_text);
                let sync_label = truncate_with_ellipsis(&raw_label, max_left_w as usize);
                let sync_w = (sync_label.chars().count() as u16).min(max_left_w);
                let sync_rect = Rect::new(top_inner.x, top_inner.y, sync_w, 1);
                let sync_color = if app.sync_status.starts_with("Error") {
                    Color::LightRed
                } else if app.sync_status == "Synced" {
                    Color::Green
                } else {
                    Color::Cyan
                };
                let sync_widget = Paragraph::new(Span::styled(
                    sync_label,
                    Style::default()
                        .fg(sync_color)
                        .add_modifier(Modifier::BOLD),
                ));
                f.render_widget(sync_widget, sync_rect);
            }
        }

        if let Some(latest) = app.is_update_available() {
            let update_label = format!(" {} ↑ [U]pdate ({}) ", APP_VERSION, latest);
            let label_w = (update_label.chars().count() as u16).min(top_inner.width);
            if label_w > 0 {
                let label_x = top_inner.x + top_inner.width.saturating_sub(label_w);
                let label_rect = Rect::new(label_x, top_inner.y, label_w, 1);
                let update_widget = Paragraph::new(Span::styled(
                    update_label,
                    Style::default()
                        .fg(Color::Black)
                        .bg(Color::LightCyan)
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                ));
                f.render_widget(update_widget, label_rect);
                app.clickable_links
                    .push((label_x, top_inner.y, label_w, RELEASES_URL.to_string()));
            }
        } else {
            let ver_label = format!("{} ", APP_VERSION);
            let label_w = (ver_label.chars().count() as u16).min(top_inner.width);
            if label_w > 0 {
                let label_x = top_inner.x + top_inner.width.saturating_sub(label_w);
                let label_rect = Rect::new(label_x, top_inner.y, label_w, 1);
                let ver_widget = Paragraph::new(Span::styled(
                    ver_label,
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ));
                f.render_widget(ver_widget, label_rect);
            }
        }
    }

    let (matches_area, guide_area) = if !app.show_guide {
        (chunks[1], None)
    } else if chunks[1].width >= 96 {
        let split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Min(58), Constraint::Length(28)])
            .split(chunks[1]);
        (split[0], Some(split[1]))
    } else {
        let split = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(6), Constraint::Length(4)])
            .split(chunks[1]);
        (split[0], Some(split[1]))
    };

    if app.matches.is_empty() {
        let empty = Paragraph::new(Line::from(Span::styled(
            "  No matches yet.",
            Style::default().fg(Color::DarkGray),
        )))
        .block(Block::default().borders(Borders::ALL).title(" Matches "));
        f.render_widget(empty, matches_area);
    } else {
        app.ensure_matches_sorted_preserving_selection();
        let max_fa_w = app
            .matches
            .iter()
            .map(|m| m.fighter_a.chars().count())
            .max()
            .unwrap_or(0);
        let rows: Vec<Row> = app
            .matches
            .iter()
            .enumerate()
            .map(|(idx, m)| {
                let (tot_a, tot_b) = m.total_scores();
                let status = if let Some(summary) = m.outcome_summary() {
                    summary
                } else {
                    match &m.active_round {
                        Some(r) if r.is_walkout() => "Walkout".to_string(),
                        Some(r) => format!("Round {}/{}", r.round_number, m.scheduled_rounds),
                        None => "Complete".to_string(),
                    }
                };
                let link_mod = Style::default().add_modifier(Modifier::UNDERLINED);

                let date_line = Line::from(m.date.format("%Y %b %d").to_string());

                let fa_len = m.fighter_a.chars().count();
                let fa_pad = " ".repeat(max_fa_w.saturating_sub(fa_len));
                let match_line = Line::from(vec![
                    Span::raw(fa_pad),
                    if m.fighter_a_boxrec_id.is_some() {
                        Span::styled(m.fighter_a.clone(), link_mod)
                    } else {
                        Span::raw(m.fighter_a.clone())
                    },
                    Span::raw(" v "),
                    if m.fighter_b_boxrec_id.is_some() {
                        Span::styled(m.fighter_b.clone(), link_mod)
                    } else {
                        Span::raw(m.fighter_b.clone())
                    },
                ]);

                let is_selected = idx == app.selected_match_idx;
                let score_line = if !is_selected && tot_a != tot_b {
                    let win_style = Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD);
                    let lose_style = Style::default().fg(Color::Gray);
                    let (style_a, style_b) = if tot_a > tot_b {
                        (win_style, lose_style)
                    } else {
                        (lose_style, win_style)
                    };
                    Line::from(vec![
                        Span::styled(format!("{:>3}", tot_a), style_a),
                        Span::styled(" - ", Style::default().fg(Color::DarkGray)),
                        Span::styled(format!("{:<3}", tot_b), style_b),
                    ])
                } else {
                    Line::from(format!("{:>3} - {:<3}", tot_a, tot_b))
                };

                let style = if is_selected {
                    Style::default()
                        .fg(Color::Black)
                        .bg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                Row::new(vec![date_line, match_line, Line::from(status), score_line]).style(style)
            })
            .collect();

        let col_spacing = if matches_area.width < 90 { 1 } else { 2 };
        let col_widths = [
            Constraint::Length(11),
            Constraint::Fill(2),
            Constraint::Fill(1),
            Constraint::Length(9),
        ];
        let table_block = Block::default().borders(Borders::ALL).title(" Matches ");
        let table_inner = table_block.inner(matches_area);

        let match_header = format!("{}Match", " ".repeat(max_fa_w.saturating_sub(1)));
        let table = Table::new(rows, col_widths)
            .column_spacing(col_spacing)
            .header(
                Row::new(vec![
                    "Date".to_string(),
                    match_header,
                    "Result".to_string(),
                    "Scorecard".to_string(),
                ])
                .style(
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
            )
            .block(table_block);

        let mut table_state = TableState::default();
        table_state.select(Some(app.selected_match_idx));
        f.render_stateful_widget(table, matches_area, &mut table_state);

        // Register clickable BoxRec fighter name regions in the Match column
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .spacing(col_spacing)
            .constraints(col_widths)
            .split(table_inner);
        let first_idx = table_state.offset();
        let max_visible_rows = table_inner.height.saturating_sub(1) as usize;
        for (vis_row, m) in app
            .matches
            .iter()
            .skip(first_idx)
            .take(max_visible_rows)
            .enumerate()
        {
            let row_y = table_inner.y + 1 + vis_row as u16;
            if row_y >= table_inner.y + table_inner.height {
                break;
            }
            let fa_full_w = m.fighter_a.chars().count() as u16;
            let fb_full_w = m.fighter_b.chars().count() as u16;
            let fa_pad_w = (max_fa_w as u16).saturating_sub(fa_full_w);

            if let Some(ref id_a) = m.fighter_a_boxrec_id {
                let url_a = boxrec_url(id_a);
                if fa_pad_w < cols[1].width {
                    let w_match = fa_full_w.min(cols[1].width - fa_pad_w);
                    if w_match > 0 {
                        app.clickable_links
                            .push((cols[1].x + fa_pad_w, row_y, w_match, url_a));
                    }
                }
            }

            if let Some(ref id_b) = m.fighter_b_boxrec_id {
                let url_b = boxrec_url(id_b);
                let match_b_offset = (max_fa_w as u16).saturating_add(3); // " v "
                if match_b_offset < cols[1].width {
                    let w_match = fb_full_w.min(cols[1].width - match_b_offset);
                    if w_match > 0 {
                        app.clickable_links.push((
                            cols[1].x + match_b_offset,
                            row_y,
                            w_match,
                            url_b,
                        ));
                    }
                }
            }
        }
    }

    if let Some(g_area) = guide_area {
        draw_zx_spectrum_guide(f, g_area);
    }

    if let Some(confirm_id) = app.confirm_delete_id {
        let target_name = app
            .matches
            .iter()
            .find(|m| m.id == confirm_id)
            .map(|m| format!("{} v {}", m.fighter_a, m.fighter_b))
            .unwrap_or_else(|| "match".to_string());
        let confirm_bar = Paragraph::new(format!(
            " Delete '{}'?   [Y]/[D] Confirm   [Esc] Cancel ",
            target_name
        ))
        .alignment(Alignment::Center)
        .style(
            Style::default()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD),
        );
        f.render_widget(confirm_bar, chunks[2]);
    } else if app.is_alert_active() && !app.status_message.is_empty() {
        let is_err = app.status_message.contains("Warning")
            || app.status_message.contains("error")
            || app.status_message.contains("Error")
            || app.status_message.contains("failed")
            || app.status_message.contains("Failed");
        let toast_style = if is_err {
            Style::default()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        };
        let toast = Paragraph::new(format!(" {} ", app.status_message))
            .alignment(Alignment::Center)
            .style(toast_style);
        f.render_widget(toast, chunks[2]);
    } else {
        let bar_text = if app.matches.is_empty() {
            " [N]ew   │   [S]ettings  [?]   │   [Q]uit "
        } else {
            " [N]ew  [O]pen  [D]elete   │   [B]oxRec  [S]ettings  [?]   │   [Q]uit "
        };
        let btn = Paragraph::new(bar_text)
            .alignment(Alignment::Center)
            .style(
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            );
        f.render_widget(btn, chunks[2]);
    }
}

fn draw_zx_spectrum_guide(f: &mut Frame, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .style(Style::default().bg(Color::Black).fg(Color::White));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let stripe_spans = vec![
        Span::styled("██", Style::default().fg(Color::LightRed)),
        Span::styled("██", Style::default().fg(Color::Yellow)),
        Span::styled("██", Style::default().fg(Color::Green)),
        Span::styled("██", Style::default().fg(Color::Cyan)),
    ];

    if inner.height >= 10 {
        let mut header_spans = stripe_spans;
        header_spans.push(Span::styled(
            " QUICK GUIDE",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ));
        let lines = vec![
            Line::from(header_spans),
            Line::from(""),
            Line::from(Span::styled(
                "1. [N]ew fight",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "   Enter names & date.",
                Style::default().fg(Color::Gray),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "2. Score each round",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "   Both start at 10.",
                Style::default().fg(Color::Gray),
            )),
            Line::from(vec![
                Span::styled("   [1]/[2]", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                Span::styled("  -1 pt", Style::default().fg(Color::Gray)),
            ]),
            Line::from(vec![
                Span::styled("   [W]/[E]", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                Span::styled("  +1 pt", Style::default().fg(Color::Gray)),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                "3. Lock & finish",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(vec![
                Span::styled("   [Enter]", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                Span::styled("  lock round", Style::default().fg(Color::Gray)),
            ]),
            Line::from(vec![
                Span::styled("   [F]", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                Span::styled("      KO / TKO", Style::default().fg(Color::Gray)),
            ]),
            Line::from(vec![
                Span::styled("   [U]", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                Span::styled("      undo", Style::default().fg(Color::Gray)),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                "[?] or [Esc] to hide",
                Style::default().fg(Color::Cyan),
            )),
        ];
        f.render_widget(Paragraph::new(lines), inner);
    } else {
        let mut line1 = stripe_spans;
        line1.push(Span::styled(
            " QUICK GUIDE   ",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ));
        line1.push(Span::styled(
            "[?] / [Esc] Hide",
            Style::default().fg(Color::Cyan),
        ));
        let line2 = Line::from(Span::styled(
            "[N]ew → [1]/[2] -1 pt, [W]/[E] +1 pt → [Enter] Lock · [F]inish · [U]ndo",
            Style::default().fg(Color::Gray),
        ));
        f.render_widget(Paragraph::new(vec![Line::from(line1), line2]), inner);
    }
}

fn draw_new_match_modal(f: &mut Frame, app: &mut App) {
    let area = centered_modal(68, 18, f.area());
    f.render_widget(Clear, area);

    let block = Block::default()
        .title(" New Match ")
        .borders(Borders::ALL)
        .style(Style::default().bg(Color::Black).fg(Color::White));
    f.render_widget(block, area);

    let inner = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);

    let field_style = |field: FormField| {
        if app.form_field == field {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        }
    };

    let fa_title = match app.input_new_boxrec_a.as_deref() {
        Some(id) => format!(" Fighter 1 (Red Corner) · BoxRec #{} ", id),
        None => " Fighter 1 (Red Corner) ".to_string(),
    };
    let (fa_vis, fa_cur) =
        visible_input_window(&app.input_fighter_a, inner[0].width.saturating_sub(2));
    let fa = Paragraph::new(fa_vis).block(
        Block::default()
            .borders(Borders::ALL)
            .title(fa_title)
            .border_style(field_style(FormField::FighterA)),
    );
    f.render_widget(fa, inner[0]);

    let fb_title = match app.input_new_boxrec_b.as_deref() {
        Some(id) => format!(" Fighter 2 (Blue Corner) · BoxRec #{} ", id),
        None => " Fighter 2 (Blue Corner) ".to_string(),
    };
    let (fb_vis, fb_cur) =
        visible_input_window(&app.input_fighter_b, inner[1].width.saturating_sub(2));
    let fb = Paragraph::new(fb_vis).block(
        Block::default()
            .borders(Borders::ALL)
            .title(fb_title)
            .border_style(field_style(FormField::FighterB)),
    );
    f.render_widget(fb, inner[1]);

    let date_text = format!(
        "◄  {}  ►   [←/→] Day  [T]oday",
        app.input_date.format("%a, %Y %b %d")
    );
    let dt = Paragraph::new(date_text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Date ")
            .border_style(field_style(FormField::Date)),
    );
    f.render_widget(dt, inner[2]);

    let rds = Paragraph::new(format!("{}  [←/→]", app.input_rounds)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Rounds ")
            .border_style(field_style(FormField::Rounds)),
    );
    f.render_widget(rds, inner[3]);

    if !app.boxrec_search_open {
        match app.form_field {
            FormField::FighterA => set_input_cursor_at(f, inner[0], fa_cur),
            FormField::FighterB => set_input_cursor_at(f, inner[1], fb_cur),
            FormField::Date | FormField::Rounds => {}
        }
    }

    if let Some(ref err) = app.modal_error {
        let err_line = Paragraph::new(err.as_str())
            .alignment(Alignment::Center)
            .style(
                Style::default()
                    .fg(Color::LightRed)
                    .add_modifier(Modifier::BOLD),
            );
        f.render_widget(err_line, inner[4]);
    }

    let help_text = match app.form_field {
        FormField::FighterA | FormField::FighterB => {
            "[Ctrl+F] BoxRec  [Tab] Field  [Enter] Next/Start  [Esc] Cancel"
        }
        FormField::Date => "[←/→] Day  [[/]] Month  [-/+] Year  [T]oday  [Enter] Start",
        FormField::Rounds => "[←/→] Rounds  [Tab/↑/↓] Field  [Enter] Next/Start  [Esc] Cancel",
    };
    let help = Paragraph::new(help_text)
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Green));
    f.render_widget(help, inner[5]);

    if app.boxrec_search_open {
        app.clickable_links.clear();
        draw_boxrec_search_overlay(f, app);
    }
}

fn draw_boxrec_search_overlay(f: &mut Frame, app: &App) {
    let area = centered_modal(66, 14, f.area());
    f.render_widget(Clear, area);

    let corner_label = match app.boxrec_search_side {
        FighterSide::FighterA => "Red Corner",
        FighterSide::FighterB => "Blue Corner",
    };
    let max_q = (area.width as usize).saturating_sub(32).max(8);
    let clipped_query = truncate_with_ellipsis(&app.boxrec_search_query, max_q);
    let block = Block::default()
        .title(format!(
            " BoxRec Search — {}: \"{}\" ",
            corner_label, clipped_query
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .style(Style::default().bg(Color::Black).fg(Color::White));
    let inner_area = block.inner(area);
    f.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(inner_area);

    let status_max_w = rows[0].width as usize;
    let (status_text, status_style) = if app.boxrec_search_loading {
        let msg = if app.boxrec_search_results.is_empty() {
            "Searching BoxRec..."
        } else {
            "Showing saved matches — searching BoxRec..."
        };
        (
            msg.to_string(),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
    } else if let Some(ref err) = app.boxrec_search_error {
        (
            truncate_with_ellipsis(err, status_max_w),
            Style::default()
                .fg(Color::LightRed)
                .add_modifier(Modifier::BOLD),
        )
    } else if app.boxrec_search_results.is_empty() {
        (
            "No matching fighters found.".to_string(),
            Style::default().fg(Color::Yellow),
        )
    } else {
        let count = app.boxrec_search_results.len();
        (
            format!(
                "{} fighter{} found — populates full name & BoxRec ID",
                count,
                if count == 1 { "" } else { "s" }
            ),
            Style::default().fg(Color::Gray),
        )
    };
    f.render_widget(
        Paragraph::new(status_text).style(status_style),
        rows[0],
    );

    let max_visible = rows[1].height as usize;
    let avail_w = rows[1].width as usize;
    let scroll_start = if app.boxrec_search_idx >= max_visible && max_visible > 0 {
        app.boxrec_search_idx + 1 - max_visible
    } else {
        0
    };

    let name_w = 24usize.min(avail_w.saturating_sub(14));
    let id_w = 9usize;
    let desc_w = avail_w.saturating_sub(3 + name_w + 1 + id_w + 2);

    let mut result_lines: Vec<Line> = Vec::new();
    for (idx, fighter) in app
        .boxrec_search_results
        .iter()
        .enumerate()
        .skip(scroll_start)
        .take(max_visible)
    {
        let selected = idx == app.boxrec_search_idx;
        let marker = if selected { " ▸ " } else { "   " };
        let name_str = format!(
            "{:<width$}",
            truncate_with_ellipsis(&fighter.full_name, name_w),
            width = name_w
        );
        let id_str = format!(
            "{:<width$}",
            truncate_with_ellipsis(&format!("#{}", fighter.boxrec_id), id_w),
            width = id_w
        );
        let desc_raw = fighter.description.as_deref().unwrap_or("");
        let desc_str = if desc_w > 0 && !desc_raw.is_empty() {
            format!("  {}", truncate_with_ellipsis(desc_raw, desc_w))
        } else {
            String::new()
        };

        if selected {
            let full = format!("{}{} {}{}", marker, name_str, id_str, desc_str);
            let padded = format!("{:<width$}", truncate_with_ellipsis(&full, avail_w), width = avail_w);
            result_lines.push(Line::from(Span::styled(
                padded,
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )));
        } else {
            result_lines.push(Line::from(vec![
                Span::raw(marker),
                Span::styled(name_str, Style::default().fg(Color::White)),
                Span::raw(" "),
                Span::styled(id_str, Style::default().fg(Color::Yellow)),
                Span::styled(desc_str, Style::default().fg(Color::DarkGray)),
            ]));
        }
    }
    f.render_widget(Paragraph::new(result_lines), rows[1]);

    let help = Paragraph::new("[↑/↓] Select   [Enter] Use Fighter   [Esc] Back")
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Green).add_modifier(Modifier::BOLD));
    f.render_widget(help, rows[2]);
}

fn draw_boxrec_modal(f: &mut Frame, app: &mut App) {
    let area = centered_modal(60, 13, f.area());
    f.render_widget(Clear, area);

    let block = Block::default()
        .title(format!(" BoxRec IDs — {} ", app.boxrec_target_title))
        .borders(Borders::ALL)
        .style(Style::default().bg(Color::Black).fg(Color::White));
    f.render_widget(block, area);

    let inner = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);

    let style_a = if app.boxrec_side == FighterSide::FighterA {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    let style_b = if app.boxrec_side == FighterSide::FighterB {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };

    let (ba_vis, ba_cur) =
        visible_input_window(&app.input_boxrec_a, inner[0].width.saturating_sub(2));
    let fa_boxrec = Paragraph::new(ba_vis).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(" {} ", app.boxrec_fighter_a_name))
            .border_style(style_a),
    );
    f.render_widget(fa_boxrec, inner[0]);

    let (bb_vis, bb_cur) =
        visible_input_window(&app.input_boxrec_b, inner[1].width.saturating_sub(2));
    let fb_boxrec = Paragraph::new(bb_vis).block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(" {} ", app.boxrec_fighter_b_name))
            .border_style(style_b),
    );
    f.render_widget(fb_boxrec, inner[1]);

    match app.boxrec_side {
        FighterSide::FighterA => set_input_cursor_at(f, inner[0], ba_cur),
        FighterSide::FighterB => set_input_cursor_at(f, inner[1], bb_cur),
    }

    if let Some(ref msg) = app.modal_error {
        let color = if msg.starts_with("Opened ") {
            Color::Cyan
        } else {
            Color::LightRed
        };
        let notice = Paragraph::new(msg.as_str())
            .alignment(Alignment::Center)
            .style(Style::default().fg(color).add_modifier(Modifier::BOLD));
        f.render_widget(notice, inner[2]);
    }

    let help = Paragraph::new("[Tab/↑/↓] Switch  [O]pen  [Enter] Save  [Esc] Cancel")
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Green));
    f.render_widget(help, inner[3]);
}

fn draw_finish_match_modal(f: &mut Frame, app: &mut App) {
    let area = centered_modal(64, 18, f.area());
    f.render_widget(Clear, area);

    let block = Block::default()
        .title(format!(" Finish Match — {} ", app.finish_target_title))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::LightRed))
        .style(Style::default().bg(Color::Black).fg(Color::White));
    f.render_widget(block, area);

    let inner = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(1),
        ])
        .split(area);

    let field_style = |field: FinishField| {
        if app.finish_field == field {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        }
    };

    let method_text = format!("◄  {}  ►", app.finish_method.description());
    let method_box = Paragraph::new(method_text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Method ")
            .border_style(field_style(FinishField::Method)),
    );
    f.render_widget(method_box, inner[0]);

    let winner_name = match app.finish_winner {
        Some(FighterSide::FighterA) => format!("{} (Red)", app.finish_fighter_a_name),
        Some(FighterSide::FighterB) => format!("{} (Blue)", app.finish_fighter_b_name),
        None => "Draw".to_string(),
    };
    let winner_text = format!("◄  {}  ►", winner_name);
    let winner_box = Paragraph::new(winner_text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Winner ")
            .border_style(field_style(FinishField::Winner)),
    );
    f.render_widget(winner_box, inner[1]);

    let round_text = format!(
        "◄  Round {} of {}  ►",
        app.finish_round, app.finish_max_rounds
    );
    let round_box = Paragraph::new(round_text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Round ")
            .border_style(field_style(FinishField::Round)),
    );
    f.render_widget(round_box, inner[2]);

    let preview = Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" 🏆 {} ", app.preview_finish_outcome()),
            Style::default()
                .fg(Color::Black)
                .bg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!("   |   Cards: {}", app.finish_cards_summary)),
    ]))
    .block(Block::default().borders(Borders::ALL).title(" Result "));
    f.render_widget(preview, inner[3]);

    let help = Paragraph::new("[↑/↓] Field   [←/→] Change   [Enter] Confirm   [Esc] Cancel")
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Green).add_modifier(Modifier::BOLD));
    f.render_widget(help, inner[4]);
}

fn draw_settings_modal(f: &mut Frame, app: &mut App) {
    let area = centered_modal(70, 22, f.area());
    f.render_widget(Clear, area);

    let block = Block::default()
        .title(" Settings ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .style(Style::default().bg(Color::Black).fg(Color::White));
    f.render_widget(block, area);

    let inner = Layout::default()
        .direction(Direction::Vertical)
        .margin(2)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);

    let field_style = |field: SettingsField| {
        if app.settings_field == field {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        }
    };

    let sync_toggle_text = if app.input_dropbox_enabled {
        "◄  Enabled  ►    [←/→]"
    } else {
        "◄  Disabled  ►   [←/→]"
    };
    let toggle_box = Paragraph::new(sync_toggle_text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Dropbox Sync ")
            .border_style(field_style(SettingsField::DropboxEnabled)),
    );
    f.render_widget(toggle_box, inner[0]);

    let (key_vis, key_cur) =
        visible_input_window(&app.input_dropbox_app_key, inner[1].width.saturating_sub(2));
    let app_key_box = Paragraph::new(key_vis).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Dropbox App Key ")
            .border_style(field_style(SettingsField::AppKey)),
    );
    f.render_widget(app_key_box, inner[1]);

    let token_inner_w = inner[2].width.saturating_sub(2);
    let (token_span, token_cur) = if !app.input_dropbox_token.is_empty() {
        let (vis, cur) = visible_input_window(&app.input_dropbox_token, token_inner_w);
        (Span::raw(vis.to_string()), cur)
    } else if app.pkce_session.is_some() {
        (
            Span::styled(
                "Paste authorization code from browser...",
                Style::default().fg(Color::DarkGray),
            ),
            0,
        )
    } else if app.settings.dropbox.refresh_token.is_some() {
        (
            Span::styled(
                "•••••••• (OAuth2 Refresh Token saved)",
                Style::default().fg(Color::DarkGray),
            ),
            0,
        )
    } else if app.settings.dropbox.access_token.is_some() {
        (
            Span::styled(
                "•••••••• (Access Token saved)",
                Style::default().fg(Color::DarkGray),
            ),
            0,
        )
    } else {
        (Span::raw(""), 0)
    };
    let token_title = if app.pkce_session.is_some() {
        " Authorization Code (paste from Dropbox) "
    } else {
        " Auth Code / Access Token "
    };
    let token_box = Paragraph::new(Line::from(token_span)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(token_title)
            .border_style(field_style(SettingsField::AuthCodeOrToken)),
    );
    f.render_widget(token_box, inner[2]);

    let (path_vis, path_cur) = visible_input_window(
        &app.input_dropbox_remote_path,
        inner[3].width.saturating_sub(2),
    );
    let path_box = Paragraph::new(path_vis).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Remote Path ")
            .border_style(field_style(SettingsField::RemotePath)),
    );
    f.render_widget(path_box, inner[3]);

    match app.settings_field {
        SettingsField::AppKey => set_input_cursor_at(f, inner[1], key_cur),
        SettingsField::AuthCodeOrToken => set_input_cursor_at(f, inner[2], token_cur),
        SettingsField::RemotePath => set_input_cursor_at(f, inner[3], path_cur),
        SettingsField::DropboxEnabled | SettingsField::Actions => {}
    }

    let action_btn_style = |action: SettingsAction| {
        if app.settings_field == SettingsField::Actions && app.settings_action == action {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::UNDERLINED)
        }
    };
    let auth_label = "[ Authorize ]";
    let sync_label = "[ Sync Now ]";
    let clear_label = "[ Clear Token ]";
    let gap = "   ";

    let actions_block = Block::default()
        .borders(Borders::ALL)
        .title(" Actions [←/→] ")
        .border_style(field_style(SettingsField::Actions));
    let actions_inner = actions_block.inner(inner[4]);
    let actions_box = Paragraph::new(Line::from(vec![
        Span::styled(auth_label, action_btn_style(SettingsAction::Authorize)),
        Span::raw(gap),
        Span::styled(sync_label, action_btn_style(SettingsAction::SyncNow)),
        Span::raw(gap),
        Span::styled(clear_label, action_btn_style(SettingsAction::ClearToken)),
    ]))
    .block(actions_block);
    f.render_widget(actions_box, inner[4]);

    if actions_inner.height > 0 {
        let gap_w = gap.chars().count() as u16;
        let auth_w = auth_label.chars().count() as u16;
        if auth_w > 0 && actions_inner.width > 0 {
            app.clickable_links.push((
                actions_inner.x,
                actions_inner.y,
                auth_w.min(actions_inner.width),
                "dropbox://oauth".to_string(),
            ));
        }
        let sync_offset = auth_w + gap_w;
        let sync_w = sync_label.chars().count() as u16;
        if sync_offset < actions_inner.width {
            app.clickable_links.push((
                actions_inner.x + sync_offset,
                actions_inner.y,
                sync_w.min(actions_inner.width - sync_offset),
                "dropbox://sync".to_string(),
            ));
        }
        let clear_offset = sync_offset + sync_w + gap_w;
        let clear_w = clear_label.chars().count() as u16;
        if clear_offset < actions_inner.width {
            app.clickable_links.push((
                actions_inner.x + clear_offset,
                actions_inner.y,
                clear_w.min(actions_inner.width - clear_offset),
                "dropbox://clear".to_string(),
            ));
        }
    }

    let status_max_w = inner[5].width as usize;
    if let Some(ref msg) = app.modal_error {
        let is_info = msg.starts_with("Browser opened") || msg.contains("cleared");
        let color = if is_info {
            Color::Cyan
        } else {
            Color::LightRed
        };
        let clipped = truncate_with_ellipsis(msg, status_max_w);
        let notice = Paragraph::new(clipped)
            .alignment(Alignment::Center)
            .style(Style::default().fg(color).add_modifier(Modifier::BOLD));
        f.render_widget(notice, inner[5]);
    } else {
        let status_color = if app.sync_status.starts_with("Error") {
            Color::LightRed
        } else if app.sync_status == "Synced" {
            Color::Green
        } else {
            Color::Cyan
        };
        let prefix = "Dropbox: ";
        let value_max = status_max_w.saturating_sub(prefix.chars().count());
        let clipped_status = truncate_with_ellipsis(&app.sync_status, value_max);
        let status_line = Paragraph::new(Line::from(vec![
            Span::styled(prefix, Style::default().fg(Color::Gray)),
            Span::styled(
                clipped_status,
                Style::default()
                    .fg(status_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]))
        .alignment(Alignment::Center);
        f.render_widget(status_line, inner[5]);
    }

    let help = Paragraph::new("[Tab/↑/↓] Field  [←/→] Select  [Enter] Save/Run  [Esc] Cancel")
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Green).add_modifier(Modifier::BOLD));
    f.render_widget(help, inner[6]);
}

fn draw_scoring(f: &mut Frame, app: &mut App) {
    let Some(ref m) = app.current_match else {
        return;
    };

    let is_active = m.active_round.is_some();
    let show_timer = is_active && m.outcome.is_none();
    let (header_area, timer_area, main_area, action_area, footer_area) =
        if show_timer {
            let root = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(3), // Match Header
                    Constraint::Length(3), // Timer Banner (single text row, no blank row above)
                    Constraint::Min(10),   // Fighter Cards + Scorecard Table
                    Constraint::Length(1), // Action Bar
                    Constraint::Length(1), // Status & Controls Bar
                ])
                .split(f.area());
            (root[0], Some(root[1]), root[2], Some(root[3]), root[4])
        } else if is_active {
            // Re-opened Walkout on an already-completed fight: omit dead Timer bar
            let root = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(3), // Match Header
                    Constraint::Min(12),   // Fighter Cards + Scorecard Table
                    Constraint::Length(1), // Action Bar
                    Constraint::Length(1), // Status & Controls Bar
                ])
                .split(f.area());
            (root[0], None, root[1], Some(root[2]), root[3])
        } else {
            let root = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([
                    Constraint::Length(3), // Match Header
                    Constraint::Min(12),   // Fighter Cards + Scorecard Table
                    Constraint::Length(1), // Status & Controls Bar
                ])
                .split(f.area());
            (root[0], None, root[1], None, root[2])
        };

    // 1. Header
    let is_walkout_stage = m
        .active_round
        .as_ref()
        .map(|r| r.is_walkout())
        .unwrap_or(false);

    let (round_status, badge_bg) = if let Some(summary) = m.outcome_summary() {
        (format!("🏆 {}", summary), Color::Green)
    } else {
        match &m.active_round {
            Some(active) if active.is_walkout() => ("WALKOUT".to_string(), Color::Magenta),
            Some(active) => (
                format!("ROUND {} / {}", active.round_number, m.scheduled_rounds),
                Color::Blue,
            ),
            None => ("Complete".to_string(), Color::DarkGray),
        }
    };

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" {} ", m.title()),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("   "),
        Span::styled(
            format!(" {} ", round_status),
            Style::default()
                .fg(if badge_bg == Color::Green {
                    Color::Black
                } else {
                    Color::White
                })
                .bg(badge_bg)
                .add_modifier(Modifier::BOLD),
        ),
    ]))
    .alignment(Alignment::Center)
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(header, header_area);

    // 2. Timer Banner (only rendered for active fights)
    if let (Some(t_area), Some(ref timer)) = (timer_area, &app.timer) {
        let total_dur = match timer.phase {
            TimerPhase::InRound { .. } | TimerPhase::Ready { .. } => {
                timer.round_duration.as_secs_f64()
            }
            TimerPhase::InBreak { .. } => timer.break_duration.as_secs_f64(),
            TimerPhase::Completed => 1.0,
        };
        let rem = timer.remaining.as_secs_f64();
        let ratio = if total_dur > 0.0 {
            (rem / total_dur).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let bar_color = if app.is_alert_active() {
            Color::LightRed
        } else {
            match timer.phase {
                TimerPhase::InRound { .. } => Color::Green,
                TimerPhase::InBreak { .. } => Color::Cyan,
                TimerPhase::Ready { .. } => Color::Magenta,
                TimerPhase::Completed => Color::DarkGray,
            }
        };

        let pause_tag = if timer.paused && timer.phase != TimerPhase::Completed {
            " [PAUSED]"
        } else {
            ""
        };
        let prompt_text = timer
            .last_prompt
            .as_ref()
            .map(|p| p.message())
            .unwrap_or_else(|| {
                if is_walkout_stage {
                    "Walkout".to_string()
                } else {
                    String::new()
                }
            });

        let label = if prompt_text.is_empty() {
            format!(
                "{} — {}{}",
                timer.phase_label(),
                timer.formatted_remaining(),
                pause_tag
            )
        } else {
            format!(
                "{} — {}{}  |  {}",
                timer.phase_label(),
                timer.formatted_remaining(),
                pause_tag,
                prompt_text
            )
        };

        let timer_title = if timer.paused {
            " Timer  [P] Resume  [T] Skip "
        } else {
            " Timer  [P]ause  [T] Skip "
        };
        let gauge = Gauge::default()
            .block(Block::default().borders(Borders::ALL).title(timer_title))
            .gauge_style(
                Style::default()
                    .fg(bar_color)
                    .bg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            )
            .ratio(ratio)
            .label(label);
        f.render_widget(gauge, t_area);
    }

    // 3. Main Area: Fighter Score Cards + Scorecard Table
    let main_split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(44), Constraint::Length(32)])
        .split(main_area);

    let cards_split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(main_split[0]);

    let (score_a, score_b) = m
        .active_round
        .as_ref()
        .map(|r| (r.fighter_a_score, r.fighter_b_score))
        .unwrap_or((0, 0));

    let fa_name = m.fighter_a.clone();
    let fb_name = m.fighter_b.clone();
    let fa_boxrec = m.fighter_a_boxrec_id.clone();
    let fb_boxrec = m.fighter_b_boxrec_id.clone();

    let (fa_badge, fa_badge_fg, fa_badge_bg, fa_caption, fb_badge, fb_badge_fg, fb_badge_bg, fb_caption) =
        if is_active {
            let cap = if is_walkout_stage {
                "WALKOUT".to_string()
            } else {
                "ROUND SCORE".to_string()
            };
            (
                format!("  {}  ", score_a),
                Color::Black,
                Color::LightRed,
                cap.clone(),
                format!("  {}  ", score_b),
                Color::Black,
                Color::LightBlue,
                cap,
            )
        } else if let Some(ref out) = m.outcome {
            let detail = if out.method == boxing_core::FinishMethod::Decision {
                out.method.short_label().to_string()
            } else {
                format!("{} (R{})", out.method.short_label(), out.round)
            };
            match out.winner {
                Some(FighterSide::FighterA) => (
                    "  WINNER  ".to_string(),
                    Color::Black,
                    Color::Green,
                    format!("Won by {}", detail),
                    "  LOSER  ".to_string(),
                    Color::White,
                    Color::DarkGray,
                    format!("Lost by {}", detail),
                ),
                Some(FighterSide::FighterB) => (
                    "  LOSER  ".to_string(),
                    Color::White,
                    Color::DarkGray,
                    format!("Lost by {}", detail),
                    "  WINNER  ".to_string(),
                    Color::Black,
                    Color::Green,
                    format!("Won by {}", detail),
                ),
                None => (
                    "  DRAW  ".to_string(),
                    Color::Black,
                    Color::Yellow,
                    format!("Draw ({})", detail),
                    "  DRAW  ".to_string(),
                    Color::Black,
                    Color::Yellow,
                    format!("Draw ({})", detail),
                ),
            }
        } else {
            (
                "  COMPLETE  ".to_string(),
                Color::White,
                Color::DarkGray,
                String::new(),
                "  COMPLETE  ".to_string(),
                Color::White,
                Color::DarkGray,
                String::new(),
            )
        };

    draw_fighter_card(
        f,
        cards_split[0],
        &fa_name,
        fa_boxrec.as_deref(),
        &fa_badge,
        fa_badge_fg,
        fa_badge_bg,
        is_active,
        &fa_caption,
        Color::LightRed,
        "[1] -1   [W] +1",
        &mut app.clickable_links,
    );

    draw_fighter_card(
        f,
        cards_split[1],
        &fb_name,
        fb_boxrec.as_deref(),
        &fb_badge,
        fb_badge_fg,
        fb_badge_bg,
        is_active,
        &fb_caption,
        Color::LightBlue,
        "[2] -1   [E] +1",
        &mut app.clickable_links,
    );

    let scroll = app.scorecard_scroll;
    if let Some(ref m_ref) = app.current_match {
        draw_scorecard_table(f, main_split[1], m_ref, scroll, &mut app.clickable_links);
    }

    let Some(ref m) = app.current_match else {
        return;
    };

    // 4. Bottom Action Bar (active fights only — spans full inner width with no right gap)
    if let (Some(act_area), Some(active)) = (action_area, &m.active_round) {
        let action_split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Fill(3),
                Constraint::Length(1),
                Constraint::Fill(2),
            ])
            .split(act_area);

        let (lock_text, lock_style) = if active.is_walkout() {
            let label = if m.locked_rounds.is_empty() && m.outcome.is_none() {
                format!(
                    " [Enter] Start Round 1 (Walkout {}-{}) ",
                    active.fighter_a_score, active.fighter_b_score
                )
            } else {
                format!(
                    " [Enter] Lock Walkout ({}-{}) ",
                    active.fighter_a_score, active.fighter_b_score
                )
            };
            (
                label,
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (
                format!(
                    " [Enter] Lock Round {} ({}-{}) ",
                    active.round_number, active.fighter_a_score, active.fighter_b_score
                ),
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )
        };

        let lock_btn = Paragraph::new(lock_text)
            .alignment(Alignment::Center)
            .style(lock_style);
        f.render_widget(lock_btn, action_split[0]);

        let stop_btn = Paragraph::new(" [F]inish Fight ")
            .alignment(Alignment::Center)
            .style(
                Style::default()
                    .fg(Color::White)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            );
        f.render_widget(stop_btn, action_split[2]);
    }

    // 5. Status & Help Footer (contextual & right-aligned so shortcuts never clip)
    let is_initial_walkout = is_walkout_stage && m.locked_rounds.is_empty() && m.outcome.is_none();
    let shortcuts = if is_initial_walkout {
        "[B]oxRec  [Esc] Matches"
    } else if is_active {
        "[0] Walkout  [B]oxRec  [U]ndo  [Esc] Matches"
    } else {
        "[F]inish  [0] Walkout  [B]oxRec  [U]ndo  [Esc] Matches"
    };
    let shortcuts_w = (shortcuts.chars().count() as u16 + 1).min(footer_area.width);
    let footer_split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(0), Constraint::Length(shortcuts_w)])
        .split(footer_area);

    if !app.status_message.is_empty() && footer_split[0].width > 1 {
        let status = Paragraph::new(format!(" {}", app.status_message))
            .style(Style::default().fg(Color::Gray));
        f.render_widget(status, footer_split[0]);
    }
    let help = Paragraph::new(shortcuts)
        .alignment(Alignment::Right)
        .style(Style::default().fg(Color::Gray));
    f.render_widget(help, footer_split[1]);
}

#[allow(clippy::too_many_arguments)]
fn draw_fighter_card(
    f: &mut Frame,
    area: Rect,
    name: &str,
    boxrec_id: Option<&str>,
    badge_text: &str,
    badge_fg: Color,
    badge_bg: Color,
    is_active: bool,
    points_caption: &str,
    accent: Color,
    hint: &str,
    clickable_links: &mut Vec<(u16, u16, u16, String)>,
) {
    let title_style = if boxrec_id.is_some() {
        Style::default()
            .fg(accent)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::default().fg(accent).add_modifier(Modifier::BOLD)
    };
    let upper_name = name.to_uppercase();
    let title_line = Line::from(vec![
        Span::raw(" "),
        Span::styled(upper_name.clone(), title_style),
        Span::raw(" "),
    ]);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(title_line)
        .border_style(Style::default().fg(accent));

    let inner = block.inner(area);
    f.render_widget(block, area);

    if let Some(id) = boxrec_id {
        let max_w = area.width.saturating_sub(4);
        let name_w = (upper_name.chars().count() as u16).min(max_w);
        if name_w > 0 {
            clickable_links.push((area.x + 2, area.y, name_w, boxrec_url(id)));
        }
    }

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            badge_text,
            Style::default()
                .fg(badge_fg)
                .bg(badge_bg)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            points_caption,
            Style::default().fg(Color::White),
        )),
    ];
    if is_active {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            hint,
            Style::default().fg(Color::Gray),
        )));
    }
    let body = Paragraph::new(lines).alignment(Alignment::Center);
    f.render_widget(body, inner);
}

fn draw_scorecard_table(
    f: &mut Frame,
    area: Rect,
    m: &boxing_core::BoxingMatch,
    scorecard_scroll: Option<usize>,
    clickable_links: &mut Vec<(u16, u16, u16, String)>,
) {
    let mut rows: Vec<Row> = Vec::new();

    // Walkout row before Round 1
    match &m.walkout_score {
        Some(w) => {
            let label_style = Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::ITALIC);
            let win_style = Style::default()
                .fg(Color::LightMagenta)
                .add_modifier(Modifier::BOLD | Modifier::ITALIC);
            let lose_style = Style::default()
                .fg(Color::Gray)
                .add_modifier(Modifier::ITALIC);
            let tie_style = Style::default()
                .fg(Color::LightMagenta)
                .add_modifier(Modifier::ITALIC);
            let (style_a, style_b) = if w.fighter_a_score > w.fighter_b_score {
                (win_style, lose_style)
            } else if w.fighter_b_score > w.fighter_a_score {
                (lose_style, win_style)
            } else {
                (tie_style, tie_style)
            };
            rows.push(Row::new(vec![
                Cell::from("Walkout").style(label_style),
                Cell::from(format!("{}", w.fighter_a_score)).style(style_a),
                Cell::from(format!("{}", w.fighter_b_score)).style(style_b),
            ]));
        }
        None => {
            let base_style = Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::ITALIC);
            if let Some(r) = m.active_round.as_ref().filter(|r| r.is_walkout()) {
                let win_style = Style::default()
                    .fg(Color::LightMagenta)
                    .add_modifier(Modifier::BOLD | Modifier::ITALIC);
                let lose_style = Style::default()
                    .fg(Color::Gray)
                    .add_modifier(Modifier::ITALIC);
                let (style_a, style_b) = if r.fighter_a_score > r.fighter_b_score {
                    (win_style, lose_style)
                } else if r.fighter_b_score > r.fighter_a_score {
                    (lose_style, win_style)
                } else {
                    (base_style, base_style)
                };
                rows.push(Row::new(vec![
                    Cell::from("Walkout").style(base_style),
                    Cell::from(format!("{}*", r.fighter_a_score)).style(style_a),
                    Cell::from(format!("{}*", r.fighter_b_score)).style(style_b),
                ]));
            } else {
                rows.push(
                    Row::new(vec![
                        Cell::from("Walkout"),
                        Cell::from("—"),
                        Cell::from("—"),
                    ])
                    .style(base_style),
                );
            }
        }
    }

    // Blank spacer row after Walkout so official rounds stand out clearly
    rows.push(Row::new(vec![String::new(), String::new(), String::new()]));

    let has_official_rounds = !m.locked_rounds.is_empty()
        || m.active_round
            .as_ref()
            .map(|r| !r.is_walkout())
            .unwrap_or(false);

    for r in &m.locked_rounds {
        let (label_style, style_a, style_b) = if r.fighter_a_score > r.fighter_b_score {
            (
                Style::default().fg(Color::LightRed),
                Style::default()
                    .fg(Color::LightRed)
                    .add_modifier(Modifier::BOLD),
                Style::default().fg(Color::Gray),
            )
        } else if r.fighter_b_score > r.fighter_a_score {
            (
                Style::default().fg(Color::LightBlue),
                Style::default().fg(Color::Gray),
                Style::default()
                    .fg(Color::LightBlue)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            let tie = Style::default().fg(Color::Yellow);
            (tie, tie, tie)
        };
        rows.push(Row::new(vec![
            Cell::from(format!("R{}", r.round_number)).style(label_style),
            Cell::from(format!("{}", r.fighter_a_score)).style(style_a),
            Cell::from(format!("{}", r.fighter_b_score)).style(style_b),
        ]));
    }

    if let Some(active) = &m.active_round {
        if !active.is_walkout() {
            let (label_style, style_a, style_b) = if active.fighter_a_score > active.fighter_b_score
            {
                (
                    Style::default().fg(Color::Cyan),
                    Style::default()
                        .fg(Color::LightCyan)
                        .add_modifier(Modifier::BOLD),
                    Style::default().fg(Color::Cyan),
                )
            } else if active.fighter_b_score > active.fighter_a_score {
                (
                    Style::default().fg(Color::Cyan),
                    Style::default().fg(Color::Cyan),
                    Style::default()
                        .fg(Color::LightCyan)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                let even = Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD);
                (even, even, even)
            };
            rows.push(Row::new(vec![
                Cell::from(format!("▶ R{}", active.round_number)).style(label_style),
                Cell::from(format!("{}*", active.fighter_a_score)).style(style_a),
                Cell::from(format!("{}*", active.fighter_b_score)).style(style_b),
            ]));
        }
    }

    if has_official_rounds {
        rows.push(Row::new(vec![String::new(), String::new(), String::new()]));
    }

    if let Some(out) = &m.outcome {
        let (col_a, col_b) = match out.winner {
            Some(FighterSide::FighterA) => (
                format!("WIN ({})", out.method.short_label()),
                format!("R{}", out.round),
            ),
            Some(FighterSide::FighterB) => (
                format!("R{}", out.round),
                format!("WIN ({})", out.method.short_label()),
            ),
            None => (
                out.method.short_label().to_string(),
                format!("R{}", out.round),
            ),
        };
        rows.push(
            Row::new(vec!["Result".to_string(), col_a, col_b]).style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        );
        rows.push(Row::new(vec![String::new(), String::new(), String::new()]));
    }

    let (tot_a, tot_b) = m.total_scores();
    let total_label_style = Style::default()
        .fg(Color::Green)
        .add_modifier(Modifier::BOLD);
    let (tot_style_a, tot_style_b) = if tot_a > tot_b {
        (
            Style::default()
                .fg(Color::LightGreen)
                .add_modifier(Modifier::BOLD),
            Style::default().fg(Color::Gray),
        )
    } else if tot_b > tot_a {
        (
            Style::default().fg(Color::Gray),
            Style::default()
                .fg(Color::LightGreen)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        (total_label_style, total_label_style)
    };
    rows.push(Row::new(vec![
        Cell::from("TOTAL").style(total_label_style),
        Cell::from(format!("{}", tot_a)).style(tot_style_a),
        Cell::from(format!("{}", tot_b)).style(tot_style_b),
    ]));

    let row_count = rows.len();
    let col_widths = [
        Constraint::Length(9),
        Constraint::Min(9),
        Constraint::Min(9),
    ];
    let inner_rows_visible = area.height.saturating_sub(3) as usize;
    let table_title = if row_count > inner_rows_visible || scorecard_scroll.is_some() {
        " Scorecard [↑/↓] "
    } else {
        " Scorecard "
    };
    let table_block = Block::default().borders(Borders::ALL).title(table_title);
    let table_inner = table_block.inner(area);
    let fa_last = fighter_last_name(&m.fighter_a);
    let fb_last = fighter_last_name(&m.fighter_b);
    let link_mod = Style::default().add_modifier(Modifier::UNDERLINED);

    let table = Table::new(rows, col_widths)
        .column_spacing(1)
        .header(
            Row::new(vec![
                Span::raw("Round"),
                if m.fighter_a_boxrec_id.is_some() {
                    Span::styled(fa_last, link_mod)
                } else {
                    Span::raw(fa_last)
                },
                if m.fighter_b_boxrec_id.is_some() {
                    Span::styled(fb_last, link_mod)
                } else {
                    Span::raw(fb_last)
                },
            ])
            .style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        )
        .block(table_block);

    // Pin to bottom (latest rounds, Result, TOTAL) unless the user scrolled up via keyboard
    let mut table_state = TableState::default();
    if row_count > 0 {
        let selected = scorecard_scroll
            .unwrap_or(row_count - 1)
            .min(row_count - 1);
        table_state.select(Some(selected));
    }
    f.render_stateful_widget(table, area, &mut table_state);

    if table_inner.height > 0 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .spacing(1)
            .constraints(col_widths)
            .split(table_inner);
        if let Some(ref id_a) = m.fighter_a_boxrec_id {
            let w = (fa_last.chars().count() as u16).min(cols[1].width);
            if w > 0 {
                clickable_links.push((cols[1].x, table_inner.y, w, boxrec_url(id_a)));
            }
        }
        if let Some(ref id_b) = m.fighter_b_boxrec_id {
            let w = (fb_last.chars().count() as u16).min(cols[2].width);
            if w > 0 {
                clickable_links.push((cols[2].x, table_inner.y, w, boxrec_url(id_b)));
            }
        }
    }
}

fn centered_modal(min_width: u16, min_height: u16, r: Rect) -> Rect {
    let width = min_width.max((r.width * 60) / 100).min(r.width.saturating_sub(2));
    let height = min_height.min(r.height.saturating_sub(2));
    let x = r.x + r.width.saturating_sub(width) / 2;
    let y = r.y + r.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use boxing_core::{
        BoxingMatch, FighterSide, FinishMethod, JsonMatchRepository, MatchOutcome, RoundScore,
        ScoringService,
    };
    use chrono::NaiveDate;
    use ratatui::{backend::TestBackend, Terminal};
    use std::path::PathBuf;

    #[test]
    fn test_home_screen_rendering_has_no_artifacts() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_test_matches.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let mut m = BoxingMatch::new(
            "Daniel Dubois",
            "Fabio Wardley",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        m.set_boxrec_id(FighterSide::FighterA, "787430");
        m.set_boxrec_id(FighterSide::FighterB, "785893");
        m.locked_rounds.push(RoundScore {
            round_number: 1,
            fighter_a_score: 10,
            fighter_b_score: 9,
        });
        m.finish_match(MatchOutcome {
            method: FinishMethod::Tko,
            winner: Some(FighterSide::FighterA),
            round: 2,
        });
        let mut m2 = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        m2.finish_match(MatchOutcome {
            method: FinishMethod::Decision,
            winner: Some(FighterSide::FighterA),
            round: 12,
        });
        // Insert older match first to verify reverse-date sorting (most recent first)
        app.matches = vec![m2, m];

        let backend = TestBackend::new(110, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();

        let mut lines = Vec::new();
        for y in 0..buf.area.height {
            let mut row = String::new();
            for x in 0..buf.area.width {
                let sym = buf[(x, y)].symbol();
                assert_eq!(
                    sym.chars().count(),
                    1,
                    "Every cell symbol must be 1 char at ({}, {}): {:?}",
                    x,
                    y,
                    sym
                );
                row.push_str(sym);
            }
            lines.push(row);
        }
        let full_screen = lines.join("\n");
        assert!(full_screen.contains("2026 Oct 17"));
        assert!(full_screen.contains("Result"));
        assert!(!full_screen.contains("Status"));
        assert!(full_screen.contains("Daniel Dubois v Fabio Wardley"));
        assert!(!full_screen.contains("Daniel Dubois v Fabio Wardley (17 Oct 2026)"));
        let dubois_row = lines
            .iter()
            .find(|l| l.contains("Daniel Dubois v Fabio Wardley"))
            .unwrap();
        let usyk_row = lines
            .iter()
            .find(|l| l.contains("Oleksandr Usyk v Tyson Fury"))
            .unwrap();
        assert_eq!(
            dubois_row.find(" v "),
            usyk_row.find(" v "),
            "The 'v' separator must stay in the exact same column across rows"
        );
        assert!(
            full_screen.find("2026 Oct 17").unwrap() < full_screen.find("2024 May 18").unwrap(),
            "Matches should be sorted in reverse date order (most recent first)"
        );
        assert!(full_screen.contains(APP_VERSION));
        assert!(full_screen.contains("Dubois by TKO (R2)"));
        assert!(full_screen.contains(" 10 - 9  "));
        assert!(full_screen.contains("  0 - 0  "));
        assert!(!full_screen.contains("Dubois 10 - 9 Wardley"));
        assert!(full_screen.contains("[N]ew  [O]pen  [D]elete   │   [B]oxRec  [S]ettings  [?]   │   [Q]uit"));
        assert!(!full_screen.contains("[F]inish"));
        assert!(!full_screen.contains("[Enter] Open"));
        assert!(!full_screen.contains("FINAL:"));
        assert!(!full_screen.contains("Walkout"));
        assert_eq!(app.clickable_links.len(), 2);

        // Verify the green action bar is 1 row high at the bottom of the inner area (no status row below it)
        let green_rows: Vec<u16> = (0..buf.area.height)
            .filter(|&y| (0..buf.area.width).any(|x| buf[(x, y)].bg == Color::Green))
            .collect();
        assert_eq!(green_rows, vec![buf.area.height - 2]);

        // Verify update indicator and clickable GitHub Releases link when behind latest version
        app.latest_release_version = Some("v99.0.0".to_string());
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf_upd = terminal.backend().buffer();
        let mut upd_lines = Vec::new();
        for y in 0..buf_upd.area.height {
            let mut row = String::new();
            for x in 0..buf_upd.area.width {
                row.push_str(buf_upd[(x, y)].symbol());
            }
            upd_lines.push(row);
        }
        let upd_screen = upd_lines.join("\n");
        assert!(upd_screen.contains("↑ [U]pdate (v99.0.0)"));
        assert!(app
            .clickable_links
            .iter()
            .any(|(_, _, _, url)| url == RELEASES_URL));

        // Verify transient error toast displays on Home when an alert is active
        app.status_message = "Dropbox sync error: offline".to_string();
        app.alert_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf_toast = terminal.backend().buffer();
        let toast_screen: String = (0..buf_toast.area.height)
            .map(|y| {
                (0..buf_toast.area.width)
                    .map(|x| buf_toast[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(toast_screen.contains("Dropbox sync error: offline"));

        // Verify empty-state contextual hiding (hides [O]pen, [D]elete, [B]oxRec)
        app.matches.clear();
        app.alert_until = None;
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf_empty = terminal.backend().buffer();
        let empty_screen: String = (0..buf_empty.area.height)
            .map(|y| {
                (0..buf_empty.area.width)
                    .map(|x| buf_empty[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(empty_screen.contains("No matches yet."));
        assert!(empty_screen.contains("[N]ew   │   [S]ettings  [?]   │   [Q]uit"));
        assert!(!empty_screen.contains("[O]pen"));
        assert!(!empty_screen.contains("[D]elete"));
        assert!(!empty_screen.contains("[B]oxRec"));
    }

    #[test]
    fn test_scoring_screen_completed_fight_layout_and_spacing() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_test_matches.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let mut m = BoxingMatch::new(
            "Daniel Dubois",
            "Fabio Wardley",
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
        );
        m.set_boxrec_id(FighterSide::FighterA, "787430");
        m.set_boxrec_id(FighterSide::FighterB, "785893");
        // Walkout 9-10
        m.deduct_point(FighterSide::FighterA);
        m.lock_round();
        // Round 1 10-9
        m.deduct_point(FighterSide::FighterB);
        m.lock_round();
        // TKO in Round 2
        m.finish_match(MatchOutcome {
            method: FinishMethod::Tko,
            winner: Some(FighterSide::FighterA),
            round: 2,
        });

        app.start_scoring_match(m);

        let backend = TestBackend::new(110, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();

        let mut lines = Vec::new();
        for y in 0..buf.area.height {
            let mut row = String::new();
            for x in 0..buf.area.width {
                row.push_str(buf[(x, y)].symbol());
            }
            lines.push(row);
        }
        let full_screen = lines.join("\n");

        // Issue #11: verbose header score removed
        assert!(!full_screen.contains("Score: Daniel Dubois"));
        // Issue #12: round scoring shortcuts hidden on completed fight
        assert!(!full_screen.contains("[1] -1"));
        assert!(!full_screen.contains("[2] -1"));
        // Dead timer banner and duplicate bottom outcome bar hidden on completed fight
        assert!(!full_screen.contains("Timer"));
        assert!(!full_screen.contains("COMPLETE — 00:00"));
        assert!(!full_screen.contains("✅"));
        // Issue #13: winner and loser clearly shown instead of FINAL
        assert!(full_screen.contains("WINNER"));
        assert!(full_screen.contains("LOSER"));
        assert!(!full_screen.contains("FINAL"));
        // Issue #14: capitalised border title present, centred standard-case duplicate removed
        assert!(full_screen.contains("DANIEL DUBOIS"));
        assert!(full_screen.contains("FABIO WARDLEY"));
        let card_body = lines[6..].join("\n");
        assert!(!card_body.contains("Daniel Dubois"));
        assert!(!card_body.contains("Fabio Wardley"));
        // Issue #15: spacing after Walkout, before Result, and before TOTAL
        let walkout_row = lines
            .iter()
            .position(|l| l.contains("Walkout"))
            .expect("Walkout row");
        let r1_row = lines
            .iter()
            .position(|l| l.contains("R1"))
            .expect("R1 row");
        let result_row = lines
            .iter()
            .position(|l| l.contains("WIN (TKO)"))
            .expect("Result row");
        let total_row = lines
            .iter()
            .position(|l| l.contains("TOTAL"))
            .expect("TOTAL row");
        assert!(r1_row >= walkout_row + 2, "Expected blank line after Walkout");
        assert!(result_row >= r1_row + 2, "Expected blank line before Result");
        assert!(
            total_row >= result_row + 2,
            "Expected blank line between Result and TOTAL"
        );
    }

    #[test]
    fn test_settings_modal_rendering_and_dropbox_configuration() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_test_matches.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        app.open_settings();
        assert_eq!(app.screen, Screen::Settings);

        let backend = TestBackend::new(110, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();

        let mut lines = Vec::new();
        for y in 0..buf.area.height {
            let mut row = String::new();
            for x in 0..buf.area.width {
                let sym = buf[(x, y)].symbol();
                assert_eq!(sym.chars().count(), 1);
                row.push_str(sym);
            }
            lines.push(row);
        }
        let full_screen = lines.join("\n");
        assert!(full_screen.contains("Settings"));
        assert!(full_screen.contains("Dropbox Sync"));
        assert!(full_screen.contains("Dropbox App Key"));
        assert!(full_screen.contains("Auth Code / Access Token"));
        assert!(full_screen.contains("/matches.json"));
        assert!(full_screen.contains("[ Authorize ]"));
        assert!(full_screen.contains("[ Sync Now ]"));
        assert!(full_screen.contains("[ Clear Token ]"));

        // Verify empty App Key surfaces inline error inside Settings modal
        assert!(app.start_dropbox_oauth().is_none());
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let err_buf = terminal.backend().buffer();
        let err_screen: String = (0..err_buf.area.height)
            .map(|y| {
                (0..err_buf.area.width)
                    .map(|x| err_buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(err_screen.contains("Enter your Dropbox App Key first."));

        // Verify OAuth PKCE initiation updates state and focuses AuthCodeOrToken
        app.input_dropbox_app_key = "test_app_key_777".to_string();
        let auth_url = app.start_dropbox_oauth().expect("Should generate PKCE URL");
        assert!(auth_url.contains("client_id=test_app_key_777"));
        assert!(app.input_dropbox_enabled);
        assert_eq!(app.settings_field, SettingsField::AuthCodeOrToken);
    }

    fn render_to_string(app: &mut App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_80x24_screens_and_modals_render_cleanly() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_test_80x24.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        // 1. Active Scoring at 80x24: card hints, Finish button, Scorecard & right-aligned footer must not clip
        let mut active = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        active.lock_round(); // walkout
        active.deduct_point(FighterSide::FighterB);
        active.lock_round(); // R1 10-9
        app.start_scoring_match(active);
        let scoring_screen = render_to_string(&mut app, 80, 24);
        assert!(scoring_screen.contains("[1] -1   [W] +1"));
        assert!(scoring_screen.contains("[2] -1   [E] +1"));
        assert!(scoring_screen.contains("[F]inish Fight"));
        assert!(scoring_screen.contains("Walkout"));
        assert!(scoring_screen.contains("[Esc] Matches"));

        // 2. Finish Match modal at 80x24: concise RTD description & footer fit cleanly
        app.open_finish_match_modal_with(Some(FinishMethod::Rtd));
        let finish_screen = render_to_string(&mut app, 80, 24);
        assert!(finish_screen.contains("◄  RTD (Corner Retirement)  ►"));
        assert!(finish_screen.contains("[Enter] Confirm"));
        assert!(finish_screen.contains("[Esc] Cancel"));

        // 3. Edit BoxRec modal at 80x24: keyboard [O]pen visible
        app.screen = Screen::Scoring;
        app.open_boxrec_editor();
        let boxrec_screen = render_to_string(&mut app, 80, 24);
        assert!(boxrec_screen.contains("[O]pen"));
        assert!(boxrec_screen.contains("[Enter] Save"));

        // 4. New Match modal at 80x24: inline error renders without redundant preview box
        app.screen = Screen::Home;
        app.open_new_match_form();
        app.handle_new_match_enter();
        let new_match_screen = render_to_string(&mut app, 80, 24);
        assert!(new_match_screen.contains("Enter Fighter 1 name."));
        assert!(new_match_screen.contains("[Enter] Next/Start"));

        // 5. Settings modal at 80x24: Actions row remains intact even when sync_status is a long error
        app.screen = Screen::Home;
        app.open_settings();
        app.sync_status = "Error: Dropbox authentication expired or invalid token".to_string();
        let settings_screen = render_to_string(&mut app, 80, 24);
        assert!(settings_screen.contains("[ Authorize ]"));
        assert!(settings_screen.contains("[ Sync Now ]"));
        assert!(settings_screen.contains("[ Clear Token ]"));
        assert!(settings_screen.contains("[Esc] Cancel"));
    }

    #[test]
    fn test_long_token_input_scrolls_horizontally_in_settings_modal() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_test_scroll.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        app.open_settings();
        app.settings_field = SettingsField::AuthCodeOrToken;
        app.input_dropbox_token = format!("{}{}", "a".repeat(120), "TAIL_TOKEN_999");

        let screen = render_to_string(&mut app, 80, 24);
        assert!(
            screen.contains("TAIL_TOKEN_999"),
            "Long Dropbox tokens must scroll horizontally so the typed/pasted tail stays visible"
        );
    }

    #[test]
    fn test_timer_bar_height_is_single_text_row_issue_26() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_issue26.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let mut active = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        active.lock_round(); // walkout -> now Round 1 active
        app.start_scoring_match(active);

        let backend = TestBackend::new(110, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();

        let rows: Vec<String> = (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect();
        let timer_text_y = rows
            .iter()
            .position(|r| r.contains("ROUND 1 — 03:00"))
            .expect("Timer text row must exist");

        // Row directly above the timer text must be the top border ("Timer"), NOT an empty green bar row
        let row_above = &rows[timer_text_y - 1];
        assert!(
            row_above.contains("Timer"),
            "Timer bar must be 1 inner row tall with border directly above text; got: {}",
            row_above
        );
        assert!(
            rows[timer_text_y + 1].contains('└'),
            "Bottom border must sit directly beneath timer text row"
        );
    }

    #[test]
    fn test_action_bar_fills_full_width_without_right_gap_issue_25() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_issue25.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let mut active = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        active.lock_round(); // R1 active
        app.start_scoring_match(active);

        for width in [80u16, 104, 140, 141] {
            let height = 24u16;
            let backend = TestBackend::new(width, height);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            let buf = terminal.backend().buffer();

            // Action bar sits 1 row above the footer inside margin(1): height - 3
            let action_y = height - 3;
            let right_inner_x = width - 2;
            assert_eq!(
                buf[(right_inner_x, action_y)].bg,
                Color::Red,
                "Action bar must reach the rightmost inner column (width={}) with no right-hand gap",
                width
            );
        }
    }

    #[test]
    fn test_scoring_screen_uses_plain_shortcuts_without_hieroglyphics_issue_23() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_issue23.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let mut active = BoxingMatch::new(
            "Anthony Joshua",
            "Daniel Dubois",
            NaiveDate::from_ymd_opt(2024, 9, 21).unwrap(),
        );
        active.lock_round(); // R1 active
        app.start_scoring_match(active);

        let screen = render_to_string(&mut app, 104, 24);
        assert!(screen.contains("[1] -1   [W] +1"));
        assert!(screen.contains("[2] -1   [E] +1"));
        assert!(!screen.contains("[+1] ! / W"));
        assert!(!screen.contains("[+1] @ / E"));
        assert!(!screen.contains("Scoring Round 1"));
    }

    #[test]
    fn test_zx_spectrum_guide_renders_as_side_buddy_and_compact_strip_issue_24() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_issue24.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);
        app.matches.push(BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        ));
        app.show_guide = true;

        // 1. Wide terminal: side buddy next to Matches table
        let wide_backend = TestBackend::new(110, 24);
        let mut wide_term = Terminal::new(wide_backend).unwrap();
        wide_term.draw(|f| draw(f, &mut app)).unwrap();
        let wide_buf = wide_term.backend().buffer();
        let wide_str: String = (0..wide_buf.area.height)
            .map(|y| {
                (0..wide_buf.area.width)
                    .map(|x| wide_buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(wide_str.contains("Matches"));
        assert!(wide_str.contains("Oleksandr Usyk v Tyson Fury"));
        assert!(wide_str.contains("QUICK GUIDE"));
        assert!(wide_str.contains("[1]/[2]"));
        assert!(wide_str.contains("[W]/[E]"));
        // Verify ZX Spectrum 4-colour rainbow stripe cells exist
        let has_color = |c: Color| {
            (0..wide_buf.area.height).any(|y| {
                (0..wide_buf.area.width)
                    .any(|x| wide_buf[(x, y)].symbol() == "█" && wide_buf[(x, y)].fg == c)
            })
        };
        assert!(has_color(Color::LightRed));
        assert!(has_color(Color::Yellow));
        assert!(has_color(Color::Green));
        assert!(has_color(Color::Cyan));

        // 2. Narrow 80x24 terminal: compact bottom tip strip keeps Matches readable
        let narrow_str = render_to_string(&mut app, 80, 24);
        assert!(narrow_str.contains("Oleksandr Usyk v Tyson Fury"));
        assert!(narrow_str.contains("QUICK GUIDE"));
    }

    #[test]
    fn test_qa_polish_timer_title_reopened_walkout_and_80x24_walkout_footer() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_qa_polish.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        // 1. Initial Walkout at 80x24: full status fits and redundant [0] Walkout / [U]ndo are hidden
        let walkout_match = BoxingMatch::new(
            "Anthony Joshua",
            "Daniel Dubois",
            NaiveDate::from_ymd_opt(2024, 9, 21).unwrap(),
        );
        app.start_scoring_match(walkout_match.clone());
        let walkout_screen = render_to_string(&mut app, 80, 24);
        assert!(walkout_screen.contains("Walkout — [Enter] Start R1"));
        assert!(walkout_screen.contains("[B]oxRec  [Esc] Matches"));
        assert!(!walkout_screen.contains("[0] Walkout"));
        assert!(!walkout_screen.contains("[U]ndo"));

        // 2. Paused Timer title switches to [P] Resume and exposes [T] Skip
        app.lock_current_round(); // enters Round 1
        app.timer.as_mut().unwrap().paused = true;
        let paused_screen = render_to_string(&mut app, 104, 24);
        assert!(paused_screen.contains("Timer  [P] Resume  [T] Skip"));

        // 3. Re-opening Walkout (0) on an already-completed fight hides the dead Timer bar
        let mut finished = walkout_match;
        finished.finish_match(MatchOutcome {
            method: FinishMethod::Ko,
            winner: Some(FighterSide::FighterB),
            round: 5,
        });
        app.start_scoring_match(finished);
        app.open_walkout_stage();
        let reopened_screen = render_to_string(&mut app, 104, 24);
        assert!(!reopened_screen.contains("Timer"));
        assert!(!reopened_screen.contains("COMPLETE — 00:00"));
        assert!(reopened_screen.contains("[Enter] Lock Walkout"));

        // 4. Long Dropbox error string in top bar & Settings truncates cleanly with ellipsis
        app.screen = Screen::Home;
        app.settings.dropbox.enabled = true;
        app.sync_status =
            "Error: Dropbox authentication expired or invalid_access_token/very_long_detail"
                .to_string();
        let home_err = render_to_string(&mut app, 80, 24);
        assert!(home_err.contains('…'));
        app.open_settings();
        app.sync_status =
            "Error: Dropbox authentication expired or invalid_access_token/very_long_detail_extra"
                .to_string();
        let settings_err = render_to_string(&mut app, 80, 24);
        assert!(settings_err.contains('…'));
    }

    #[test]
    fn test_new_match_boxrec_search_modal_renders_cleanly_at_80x24() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_boxrec_ui.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);
        app.open_new_match_form();
        app.input_fighter_a = "usyk".to_string();

        // 1. New Match modal advertises Ctrl+F BoxRec lookup and shows linked ID badge when set
        app.input_new_boxrec_a = Some("659772".to_string());
        let modal_str = render_to_string(&mut app, 80, 24);
        assert!(modal_str.contains("[Ctrl+F] BoxRec"));
        assert!(modal_str.contains("BoxRec #659772"));
        assert!(app.clickable_links.is_empty());

        // 2. BoxRec search overlay renders cleanly at 80x24 with results and keyboard hints
        app.boxrec_search_open = true;
        app.boxrec_search_side = FighterSide::FighterA;
        app.boxrec_search_query = "usyk".to_string();
        app.boxrec_search_results = vec![
            boxing_core::BoxRecFighter {
                full_name: "Oleksandr Usyk".to_string(),
                boxrec_id: "659772".to_string(),
                description: Some("Ukrainian professional boxer".to_string()),
            },
            boxing_core::BoxRecFighter {
                full_name: "Daniel Dubois".to_string(),
                boxrec_id: "787430".to_string(),
                description: Some("British boxer".to_string()),
            },
        ];
        let overlay_str = render_to_string(&mut app, 80, 24);
        assert!(overlay_str.contains("BoxRec Search"));
        assert!(overlay_str.contains("Oleksandr Usyk"));
        assert!(overlay_str.contains("#659772"));
        assert!(overlay_str.contains("[↑/↓] Select"));
        assert!(overlay_str.contains("[Enter] Use Fighter"));
        assert!(overlay_str.contains("[Esc] Back"));
        assert!(app.clickable_links.is_empty());
    }

    #[test]
    fn test_scorecard_highlights_winning_score_bold_and_brighter_issue_29() {
        let repo = JsonMatchRepository::new(PathBuf::from("nonexistent_issue_29.json"));
        let service = ScoringService::new(repo);
        let mut app = App::new(service);

        let mut m = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        // Walkout: 10-9 Usyk
        m.deduct_point(FighterSide::FighterB);
        m.lock_round();
        // R1: 10-9 Usyk (A wins)
        m.deduct_point(FighterSide::FighterB);
        m.lock_round();
        // R2: 9-10 Fury (B wins)
        m.deduct_point(FighterSide::FighterA);
        m.lock_round();
        // R3: 10-10 (tied)
        m.lock_round();
        // R4: 10-9 Usyk (A wins -> TOTAL 39 - 38)
        m.deduct_point(FighterSide::FighterB);
        m.lock_round();
        // Active R5: 10*-9* Usyk leading
        m.deduct_point(FighterSide::FighterB);

        app.start_scoring_match(m.clone());

        let backend = TestBackend::new(104, 24);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer();

        let scorecard_x_start = 70u16;
        let find_scorecard_row = |label: &str| -> (u16, String) {
            for y in 0..buf.area.height {
                let row_str: String = (scorecard_x_start..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect();
                if row_str.contains(label) {
                    return (y, row_str);
                }
            }
            panic!("Could not find scorecard row containing '{}'", label);
        };
        let cell_at_substr = |y: u16, row_str: &str, needle: &str, occurrence: usize| {
            let mut search_from = 0usize;
            for i in 0..=occurrence {
                let rel_byte = row_str[search_from..]
                    .find(needle)
                    .unwrap_or_else(|| panic!("Missing '{}' (#{} in '{}')", needle, i, row_str));
                let byte_pos = search_from + rel_byte;
                if i == occurrence {
                    let char_col = row_str[..byte_pos].chars().count() as u16;
                    return &buf[(scorecard_x_start + char_col, y)];
                }
                search_from = byte_pos + needle.len();
            }
            unreachable!()
        };

        // 1. Locked R1 (10-9): Fighter A's 10 is BOLD + LightRed; Fighter B's 9 is non-bold + Gray
        let (r1_y, r1_str) = find_scorecard_row("R1 ");
        let r1_a = cell_at_substr(r1_y, &r1_str, "10", 0);
        let r1_b = cell_at_substr(r1_y, &r1_str, "9", 0);
        assert_eq!(r1_a.fg, Color::LightRed);
        assert!(r1_a.modifier.contains(Modifier::BOLD));
        assert_eq!(r1_b.fg, Color::Gray);
        assert!(!r1_b.modifier.contains(Modifier::BOLD));

        // 2. Locked R2 (9-10): Fighter A's 9 is non-bold + Gray; Fighter B's 10 is BOLD + LightBlue
        let (r2_y, r2_str) = find_scorecard_row("R2 ");
        let r2_a = cell_at_substr(r2_y, &r2_str, "9", 0);
        let r2_b = cell_at_substr(r2_y, &r2_str, "10", 0);
        assert_eq!(r2_a.fg, Color::Gray);
        assert!(!r2_a.modifier.contains(Modifier::BOLD));
        assert_eq!(r2_b.fg, Color::LightBlue);
        assert!(r2_b.modifier.contains(Modifier::BOLD));

        // 3. Tied R3 (10-10): both non-bold Yellow
        let (r3_y, r3_str) = find_scorecard_row("R3 ");
        let r3_a = cell_at_substr(r3_y, &r3_str, "10", 0);
        let r3_b = cell_at_substr(r3_y, &r3_str, "10", 1);
        assert_eq!(r3_a.fg, Color::Yellow);
        assert!(!r3_a.modifier.contains(Modifier::BOLD));
        assert_eq!(r3_b.fg, Color::Yellow);
        assert!(!r3_b.modifier.contains(Modifier::BOLD));

        // 4. Active R5 (10*-9*): leading 10* is BOLD + LightCyan; trailing 9* is non-bold + Cyan
        let (r5_y, r5_str) = find_scorecard_row("▶ R5");
        let r5_a = cell_at_substr(r5_y, &r5_str, "10*", 0);
        let r5_b = cell_at_substr(r5_y, &r5_str, "9*", 0);
        assert_eq!(r5_a.fg, Color::LightCyan);
        assert!(r5_a.modifier.contains(Modifier::BOLD));
        assert_eq!(r5_b.fg, Color::Cyan);
        assert!(!r5_b.modifier.contains(Modifier::BOLD));

        // 5. TOTAL (39-38): winning 39 is BOLD + LightGreen; losing 38 is non-bold + Gray
        let (tot_y, tot_str) = find_scorecard_row("TOTAL");
        let tot_a = cell_at_substr(tot_y, &tot_str, "39", 0);
        let tot_b = cell_at_substr(tot_y, &tot_str, "38", 0);
        assert_eq!(tot_a.fg, Color::LightGreen);
        assert!(tot_a.modifier.contains(Modifier::BOLD));
        assert_eq!(tot_b.fg, Color::Gray);
        assert!(!tot_b.modifier.contains(Modifier::BOLD));

        // 6. Matches list Scorecard column (unselected row): winning 39 is BOLD + White; 38 is non-bold + Gray
        let top_match = BoxingMatch::new(
            "Naoya Inoue",
            "Luis Nery",
            NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        );
        app.matches = vec![top_match, m];
        app.selected_match_idx = 0;
        app.screen = Screen::Home;
        let home_backend = TestBackend::new(104, 22);
        let mut home_term = Terminal::new(home_backend).unwrap();
        home_term.draw(|f| draw(f, &mut app)).unwrap();
        let home_buf = home_term.backend().buffer();

        let (home_y, home_row) = (0..home_buf.area.height)
            .find_map(|y| {
                let s: String = (0..home_buf.area.width)
                    .map(|x| home_buf[(x, y)].symbol())
                    .collect();
                if s.contains("39 - 38") {
                    Some((y, s))
                } else {
                    None
                }
            })
            .expect("Unselected match row with '39 - 38'");
        let idx_39 = home_row[..home_row.find("39 - 38").unwrap()].chars().count() as u16;
        let idx_38 = idx_39 + 5; // "39 - " is 5 chars
        let home_win = &home_buf[(idx_39, home_y)];
        let home_lose = &home_buf[(idx_38, home_y)];
        assert_eq!(home_win.fg, Color::White);
        assert!(home_win.modifier.contains(Modifier::BOLD));
        assert_eq!(home_lose.fg, Color::Gray);
        assert!(!home_lose.modifier.contains(Modifier::BOLD));
    }

    fn buffer_to_svg(buf: &ratatui::buffer::Buffer, title: &str) -> String {
        let cell_w = 9.0f64;
        let cell_h = 19.0f64;
        let pad_x = 18.0f64;
        let pad_y = 44.0f64;
        let bottom_pad = 16.0f64;
        let svg_w = pad_x * 2.0 + (buf.area.width as f64) * cell_w;
        let svg_h = pad_y + bottom_pad + (buf.area.height as f64) * cell_h;

        let color_hex = |c: Color, is_bg: bool| -> &'static str {
            match c {
                Color::Reset => {
                    if is_bg {
                        "#0d1117"
                    } else {
                        "#e6edf3"
                    }
                }
                Color::Black => "#0d1117",
                Color::Red => "#da3633",
                Color::Green => "#2ea043",
                Color::Yellow => "#d29922",
                Color::Blue => "#1f6feb",
                Color::Magenta => "#8957e5",
                Color::Cyan => "#39c5cf",
                Color::Gray => "#8b949e",
                Color::DarkGray => "#484f58",
                Color::LightRed => "#ff7b72",
                Color::LightGreen => "#3fb950",
                Color::LightYellow => "#e3b341",
                Color::LightBlue => "#58a6ff",
                Color::LightMagenta => "#d2a8ff",
                Color::LightCyan => "#56d4dd",
                Color::White => "#f0f6fc",
                _ => {
                    if is_bg {
                        "#0d1117"
                    } else {
                        "#e6edf3"
                    }
                }
            }
        };

        let xml_escape = |s: &str| -> String {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };

        let mut out = String::new();
        out.push_str(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {svg_w} {svg_h}" width="100%">
  <defs>
    <style>
      .term-text {{
        font-family: "JetBrains Mono", "Fira Code", "SFMono-Regular", Consolas, "Liberation Mono", Menlo, monospace;
        font-size: 14px;
        white-space: pre;
      }}
      .title-text {{
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif;
        font-size: 12px;
        fill: #8b949e;
        font-weight: 600;
      }}
    </style>
  </defs>
  <rect width="{svg_w}" height="{svg_h}" rx="10" ry="10" fill="#0d1117" stroke="#30363d" stroke-width="1.5"/>
  <rect width="{svg_w}" height="32" rx="10" ry="10" fill="#161b22"/>
  <rect y="22" width="{svg_w}" height="10" fill="#161b22"/>
  <line x1="0" y1="32" x2="{svg_w}" y2="32" stroke="#30363d" stroke-width="1"/>
  <circle cx="18" cy="16" r="6" fill="#ff5f56"/>
  <circle cx="38" cy="16" r="6" fill="#ffbd2e"/>
  <circle cx="58" cy="16" r="6" fill="#27c93f"/>
  <text x="{}" y="20" text-anchor="middle" class="title-text">{}</text>
"##,
            svg_w / 2.0,
            xml_escape(title)
        ));

        // 1. Render cell backgrounds
        for y in 0..buf.area.height {
            let mut x = 0;
            while x < buf.area.width {
                let bg = buf[(x, y)].bg;
                if bg != Color::Reset && bg != Color::Black {
                    let start_x = x;
                    while x < buf.area.width && buf[(x, y)].bg == bg {
                        x += 1;
                    }
                    let rx = pad_x + (start_x as f64) * cell_w;
                    let ry = pad_y + (y as f64) * cell_h;
                    let rw = ((x - start_x) as f64) * cell_w;
                    out.push_str(&format!(
                        r#"  <rect x="{rx:.1}" y="{ry:.1}" width="{rw:.1}" height="{cell_h:.1}" fill="{}"/>"#,
                        color_hex(bg, true)
                    ));
                    out.push('\n');
                } else {
                    x += 1;
                }
            }
        }

        // 2. Render cell glyphs
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                let cell = &buf[(x, y)];
                let sym = cell.symbol();
                if sym.trim().is_empty() {
                    continue;
                }
                let cx = pad_x + (x as f64) * cell_w;
                let cy = pad_y + (y as f64) * cell_h + 14.5;
                let fg = color_hex(cell.fg, false);
                let mut attrs = String::new();
                if cell.modifier.contains(Modifier::BOLD) {
                    attrs.push_str(r#" font-weight="bold""#);
                }
                if cell.modifier.contains(Modifier::ITALIC) {
                    attrs.push_str(r#" font-style="italic""#);
                }
                if cell.modifier.contains(Modifier::UNDERLINED) {
                    attrs.push_str(r#" text-decoration="underline""#);
                }
                out.push_str(&format!(
                    r#"  <text x="{cx:.1}" y="{cy:.1}" fill="{fg}" class="term-text"{attrs}>{}</text>"#,
                    xml_escape(sym)
                ));
                out.push('\n');
            }
        }

        out.push_str("</svg>\n");
        out
    }

    #[test]
    #[ignore]
    fn generate_readme_screenshots() {
        let test_db = PathBuf::from("../../matches.test.json");
        let repo = JsonMatchRepository::new(test_db);
        let service = ScoringService::new(repo);
        let mut app = App::new(service);
        app.status_message = format!("Loaded matches.test.json ({} matches)", app.matches.len());

        // 1. Matches (Home) screen
        let backend_home = TestBackend::new(104, 22);
        let mut term_home = Terminal::new(backend_home).unwrap();
        term_home.draw(|f| draw(f, &mut app)).unwrap();
        let svg_home = buffer_to_svg(term_home.backend().buffer(), "boxing — Matches");
        std::fs::create_dir_all("../../docs").unwrap();
        std::fs::write("../../docs/matches-screen.svg", svg_home).unwrap();

        // 2. Live Scoring screen (in-progress fight: Usyk vs Fury Round 7)
        let mut live_match = BoxingMatch::new(
            "Oleksandr Usyk",
            "Tyson Fury",
            NaiveDate::from_ymd_opt(2024, 5, 18).unwrap(),
        );
        live_match.set_boxrec_id(FighterSide::FighterA, "659772");
        live_match.set_boxrec_id(FighterSide::FighterB, "479205");
        // Lock walkout (10-9) and Rounds 1..=6
        live_match.deduct_point(FighterSide::FighterB);
        live_match.lock_round();
        let r_scores = [(10, 9), (10, 9), (9, 10), (9, 10), (9, 10), (9, 10)];
        for (sa, sb) in r_scores {
            for _ in 0..(10 - sa) {
                live_match.deduct_point(FighterSide::FighterA);
            }
            for _ in 0..(10 - sb) {
                live_match.deduct_point(FighterSide::FighterB);
            }
            live_match.lock_round();
        }
        // In Round 7, Usyk 10 - 9 Fury so far
        live_match.deduct_point(FighterSide::FighterB);
        app.start_scoring_match(live_match);
        if let Some(ref mut t) = app.timer {
            t.remaining = std::time::Duration::from_secs(84); // 01:24 remaining in Round 7
        }

        let backend_scoring = TestBackend::new(104, 24);
        let mut term_scoring = Terminal::new(backend_scoring).unwrap();
        term_scoring.draw(|f| draw(f, &mut app)).unwrap();
        let svg_scoring = buffer_to_svg(term_scoring.backend().buffer(), "boxing — Scoring");
        std::fs::write("../../docs/scoring-screen.svg", svg_scoring).unwrap();
    }
}
