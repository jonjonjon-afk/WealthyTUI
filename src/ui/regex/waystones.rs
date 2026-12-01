use super::*;

/// Fixed checkbox cell: `[ ] Unwanted` is 12 columns. A single width keeps every group's
/// `[x]`/`[ ]` on the same grid.
const WAYSTONE_CELL: u16 = 12;
/// Fixed yield-field cell: `[    ] Drop` is 11 columns. The box comes first and the label follows.
const WAYSTONE_STAT_CELL: u16 = 12;
/// Two columns start at 80 inner columns. Terminal width 88 is the first wide terminal.
const WAYSTONE_WIDE_MIN: u16 = 80;
const COLUMN_GAP: u16 = 3;

/// The controls block height, including its section heading. Shared by the renderer and the
/// scroll-bound calculator so the list can never scroll under a clipped control.
pub(in crate::ui) fn waystone_controls_height(width: u16) -> u16 {
    let wide = width >= WAYSTONE_WIDE_MIN;
    let (left_width, right_width) = if wide {
        column_widths(width)
    } else {
        (width, width)
    };
    let rarity_rows = regex_toggle_grid_rows(3, left_width, WAYSTONE_CELL);
    let state_rows = regex_toggle_grid_rows(4, left_width, WAYSTONE_CELL);
    let stat_rows = regex_toggle_grid_rows(5, right_width, WAYSTONE_STAT_CELL);
    let target_rows = regex_toggle_grid_rows(2, right_width, WAYSTONE_CELL);
    let match_rows = regex_toggle_grid_rows(2, right_width, WAYSTONE_CELL);
    if wide {
        let left = (1 + rarity_rows) + (1 + state_rows) + 2 + 2;
        let right = (1 + stat_rows) + (1 + target_rows) + (1 + match_rows);
        1 + left.max(right)
    } else {
        // Rarity, state, tier, revives, yield, mods, match.
        1 + (1 + rarity_rows)
            + (1 + state_rows)
            + 2
            + 2
            + (1 + stat_rows)
            + (1 + target_rows)
            + (1 + match_rows)
    }
}

fn column_widths(width: u16) -> (u16, u16) {
    let left = width.saturating_sub(COLUMN_GAP) / 2;
    let right = width.saturating_sub(left + COLUMN_GAP);
    (left, right)
}

pub(in crate::ui::regex) fn render_waystones(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    area: Rect,
) {
    let title = match &state.waystone_catalog {
        Some(catalog) if catalog.patch == "local" => "Waystones · local data".to_owned(),
        Some(catalog) => format!("Waystones · {}", catalog.patch),
        None => "Waystones".to_owned(),
    };
    let hint = if state.tablet_local {
        "Local data folder · Refresh re-reads it"
    } else if state.tablet_stale {
        "Cached data · Refresh to try again"
    } else {
        "Click the regex to copy · / search · Refresh updates data"
    };
    let Some(inner) = regex_popup_shell(hits, frame, area, &title, hint) else {
        return;
    };
    let bottom = inner.y + inner.height - 1;

    if let Some(error) = &state.tablet_error {
        frame.render_widget(
            Paragraph::new(error.as_str())
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(crate::theme::DANGER)),
            Rect::new(
                inner.x,
                inner.y,
                inner.width,
                inner.height.saturating_sub(2),
            ),
        );
        let retry =
            crate::theme::button(frame, inner, inner.x, bottom.saturating_sub(1), "[Retry]");
        hits.push(retry, Action::RegexRetry);
        return;
    }
    let Some(catalog) = &state.waystone_catalog else {
        frame.render_widget(
            Paragraph::new("Loading regex data from poe2.re…")
                .style(Style::default().fg(crate::theme::MUTED)),
            inner,
        );
        return;
    };

    let wide = inner.width >= WAYSTONE_WIDE_MIN;
    let rarity_items = vec![
        (
            "Rare".to_owned(),
            state.waystone_builder.rarities.rare,
            Action::WaystoneToggleRarity(TabletRarity::Rare),
        ),
        (
            "Magic".to_owned(),
            state.waystone_builder.rarities.magic,
            Action::WaystoneToggleRarity(TabletRarity::Magic),
        ),
        (
            "Normal".to_owned(),
            state.waystone_builder.rarities.normal,
            Action::WaystoneToggleRarity(TabletRarity::Normal),
        ),
    ];
    let state_items = vec![
        (
            "Corr".to_owned(),
            state.waystone_builder.state.corrupted,
            Action::WaystoneToggleState(WaystoneState::Corrupted),
        ),
        (
            "Uncorr".to_owned(),
            state.waystone_builder.state.uncorrupted,
            Action::WaystoneToggleState(WaystoneState::Uncorrupted),
        ),
        (
            "Delir".to_owned(),
            state.waystone_builder.state.delirious,
            Action::WaystoneToggleState(WaystoneState::Delirious),
        ),
        (
            "R10".to_owned(),
            state.waystone_builder.round10,
            Action::WaystoneToggleRound10,
        ),
    ];
    let target_items = vec![
        (
            "Wanted".to_owned(),
            state.waystone_target == WaystoneTarget::Wanted,
            Action::WaystoneSetTarget(WaystoneTarget::Wanted),
        ),
        (
            "Unwanted".to_owned(),
            state.waystone_target == WaystoneTarget::Unwanted,
            Action::WaystoneSetTarget(WaystoneTarget::Unwanted),
        ),
    ];
    let match_items = vec![
        (
            "Any".to_owned(),
            state.waystone_builder.wanted_match == crate::waystones::WaystoneMatch::Any,
            Action::WaystoneSetMatch(crate::waystones::WaystoneMatch::Any),
        ),
        (
            "All".to_owned(),
            state.waystone_builder.wanted_match == crate::waystones::WaystoneMatch::All,
            Action::WaystoneSetMatch(crate::waystones::WaystoneMatch::All),
        ),
    ];
    let stats = [
        (WaystoneNumberField::ItemRarity, "IIR"),
        (WaystoneNumberField::PackSize, "Pack"),
        (WaystoneNumberField::MonsterRarity, "Rar"),
        (WaystoneNumberField::MonsterEffectiveness, "Eff"),
        (WaystoneNumberField::WaystoneDropChance, "Drop"),
    ];

    let controls_height = waystone_controls_height(inner.width);
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(controls_height),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(1),
    ])
    .split(inner);
    render_regex_tabs(state, hits, frame, chunks[0]);

    // Output.
    let regex = state.waystone_builder.build_regex(catalog);
    render_regex_output(
        hits,
        frame,
        chunks[1],
        &regex,
        "Choose a rarity, tier, state, yield value or modifier.",
        Action::WaystoneClear,
    );

    // Controls.
    let controls = regex_section(frame, chunks[2], "Waystone filters");
    if wide {
        let (left_width, right_width) = column_widths(controls.width);
        let right_x = controls.x + left_width + COLUMN_GAP;

        let mut y = controls.y;
        regex_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Rarity");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            WAYSTONE_CELL,
            &rarity_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, left_width, 1), "State");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            left_width,
            WAYSTONE_CELL,
            &state_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Tier");
        y += 1;
        render_stepper_pair(
            frame,
            hits,
            controls,
            controls.x,
            y,
            StepperPair {
                min: state.waystone_builder.tier_min,
                max: state.waystone_builder.tier_max,
                min_minus: Action::WaystoneTierStep(WaystoneTierField::Min, -1),
                min_plus: Action::WaystoneTierStep(WaystoneTierField::Min, 1),
                max_minus: Action::WaystoneTierStep(WaystoneTierField::Max, -1),
                max_plus: Action::WaystoneTierStep(WaystoneTierField::Max, 1),
            },
        );
        y += 1;
        regex_group_title(frame, Rect::new(controls.x, y, left_width, 1), "Revives");
        y += 1;
        render_stepper_pair(
            frame,
            hits,
            controls,
            controls.x,
            y,
            StepperPair {
                min: state.waystone_builder.revives_min,
                max: state.waystone_builder.revives_max,
                min_minus: Action::WaystoneReviveStep(WaystoneReviveField::Min, -1),
                min_plus: Action::WaystoneReviveStep(WaystoneReviveField::Min, 1),
                max_minus: Action::WaystoneReviveStep(WaystoneReviveField::Max, -1),
                max_plus: Action::WaystoneReviveStep(WaystoneReviveField::Max, 1),
            },
        );

        let mut y = controls.y;
        regex_group_title(frame, Rect::new(right_x, y, right_width, 1), "Yield");
        y += 1;
        y += render_waystone_stat_grid(
            state,
            hits,
            frame,
            Rect::new(right_x, y, right_width, 1),
            WAYSTONE_STAT_CELL,
            &stats,
        );
        regex_group_title(frame, Rect::new(right_x, y, right_width, 1), "Mods");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            WAYSTONE_CELL,
            &target_items,
        );
        regex_group_title(frame, Rect::new(right_x, y, right_width, 1), "Match");
        y += 1;
        render_regex_toggle_grid(
            frame,
            hits,
            right_x,
            y,
            right_width,
            WAYSTONE_CELL,
            &match_items,
        );
    } else {
        let mut y = controls.y;
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Rarity");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            WAYSTONE_CELL,
            &rarity_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "State");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            WAYSTONE_CELL,
            &state_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Tier");
        y += 1;
        render_stepper_pair(
            frame,
            hits,
            controls,
            controls.x,
            y,
            StepperPair {
                min: state.waystone_builder.tier_min,
                max: state.waystone_builder.tier_max,
                min_minus: Action::WaystoneTierStep(WaystoneTierField::Min, -1),
                min_plus: Action::WaystoneTierStep(WaystoneTierField::Min, 1),
                max_minus: Action::WaystoneTierStep(WaystoneTierField::Max, -1),
                max_plus: Action::WaystoneTierStep(WaystoneTierField::Max, 1),
            },
        );
        y += 1;
        regex_group_title(
            frame,
            Rect::new(controls.x, y, controls.width, 1),
            "Revives",
        );
        y += 1;
        render_stepper_pair(
            frame,
            hits,
            controls,
            controls.x,
            y,
            StepperPair {
                min: state.waystone_builder.revives_min,
                max: state.waystone_builder.revives_max,
                min_minus: Action::WaystoneReviveStep(WaystoneReviveField::Min, -1),
                min_plus: Action::WaystoneReviveStep(WaystoneReviveField::Min, 1),
                max_minus: Action::WaystoneReviveStep(WaystoneReviveField::Max, -1),
                max_plus: Action::WaystoneReviveStep(WaystoneReviveField::Max, 1),
            },
        );
        y += 1;
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Yield");
        y += 1;
        y += render_waystone_stat_grid(
            state,
            hits,
            frame,
            Rect::new(controls.x, y, controls.width, 1),
            WAYSTONE_STAT_CELL,
            &stats,
        );
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Mods");
        y += 1;
        y += render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            WAYSTONE_CELL,
            &target_items,
        );
        regex_group_title(frame, Rect::new(controls.x, y, controls.width, 1), "Match");
        y += 1;
        render_regex_toggle_grid(
            frame,
            hits,
            controls.x,
            y,
            controls.width,
            WAYSTONE_CELL,
            &match_items,
        );
    }

    // Search sits directly above the list it filters.
    let searcharea = chunks[3];
    render_regex_search(
        frame,
        hits,
        searcharea,
        &state.waystone_search,
        state.waystone_search_focused,
        Action::WaystoneFocusSearch,
    );

    // List.
    let list_area = regex_section(frame, chunks[4], "Waystone modifiers");
    let rows = catalog.visible(&state.waystone_search, None);
    let target = state.waystone_target.label();
    let target_width = display_width(target) as u16;
    if list_area.width > target_width + 22 {
        frame.render_widget(
            Paragraph::new("    Value     Modifier")
                .style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(
                list_area.x,
                list_area.y,
                list_area.width.saturating_sub(target_width + 1),
                1,
            ),
        );
        frame.render_widget(
            Paragraph::new(target).style(
                Style::default()
                    .fg(crate::theme::MUTED)
                    .add_modifier(Modifier::BOLD),
            ),
            Rect::new(
                list_area.x + list_area.width.saturating_sub(target_width),
                list_area.y,
                target_width,
                1,
            ),
        );
    } else {
        frame.render_widget(
            Paragraph::new(truncate_display(
                "    Value     Modifier",
                list_area.width as usize,
            ))
            .style(Style::default().fg(crate::theme::MUTED)),
            Rect::new(list_area.x, list_area.y, list_area.width, 1),
        );
    }
    let body = Rect::new(
        list_area.x,
        list_area.y + 1,
        list_area.width,
        list_area.height.saturating_sub(1),
    );
    hits.push(body, Action::WaystoneScrollTarget);
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No waystone modifiers match this search.")
                .style(Style::default().fg(crate::theme::MUTED)),
            body,
        );
    } else {
        let body_height = body.height as usize;
        let scroll = state
            .waystone_scroll
            .min(rows.len().saturating_sub(body_height));
        for (offset, token) in rows.iter().skip(scroll).take(body_height).enumerate() {
            let row_y = body.y + offset as u16;
            let wanted = state.waystone_builder.is_wanted(token.id);
            let unwanted = state.waystone_builder.is_unwanted(token.id);
            let selected_in_target = match state.waystone_target {
                WaystoneTarget::Wanted => wanted,
                WaystoneTarget::Unwanted => unwanted,
            };
            let marker = if selected_in_target {
                "[x]"
            } else if wanted || unwanted {
                "[o]"
            } else {
                "[ ]"
            };
            let tier_colour = waystone_tier_colour(&token.tags);
            let style = if selected_in_target {
                Style::default()
                    .fg(crate::theme::ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else if wanted || unwanted {
                Style::default()
                    .fg(tier_colour)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(tier_colour)
            };
            let row_rect = Rect::new(body.x, row_y, body.width, 1);
            frame.render_widget(Paragraph::new(marker).style(style), row_rect);
            let show_value = selected_in_target && !token.ranges.is_empty();
            // Wide enough for three-digit ranges such as [80-300] and [100-300].
            let value_width = 9;
            let text_x = body.x + 4 + value_width + 1;
            let text_width = body.width.saturating_sub(text_x.saturating_sub(body.x));
            frame.render_widget(
                Paragraph::new(truncate_display(&token.display_text(), text_width as usize))
                    .style(style),
                Rect::new(text_x, row_y, text_width, 1),
            );
            if show_value {
                let box_x = body.x + 4;
                let focus = state.waystone_value_focus == Some((state.waystone_target, token.id));
                let current = match state.waystone_target {
                    WaystoneTarget::Wanted => state.waystone_builder.wanted_value(token.id),
                    WaystoneTarget::Unwanted => state.waystone_builder.unwanted_value(token.id),
                };
                let value_text = if focus {
                    format!("[{:<3}_]", state.waystone_value_input)
                } else {
                    current
                        .map(|value| format!("[{value:>3} ]"))
                        .unwrap_or_else(|| {
                            token
                                .ranges
                                .first()
                                .map(|(min, max)| format!("[{min}-{max}]"))
                                .unwrap_or_else(|| "[    ]".to_owned())
                        })
                };
                let value_style = if focus || current.is_some() {
                    Style::default()
                        .fg(crate::theme::ACCENT)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(crate::theme::MUTED)
                };
                frame.render_widget(
                    Paragraph::new(truncate_display(&value_text, value_width as usize))
                        .style(value_style),
                    Rect::new(box_x, row_y, value_width, 1),
                );
                hits.push(
                    Rect::new(box_x, row_y, value_width, 1),
                    Action::WaystoneFocusValue(token.id),
                );
            }
            hits.push(row_rect, Action::WaystoneToggleMod(token.id));
        }
    }

    let footer = chunks[5];
    let wanted = state.waystone_builder.wanted.len();
    let unwanted = state.waystone_builder.unwanted.len();
    let mod_word = if rows.len() == 1 { "mod" } else { "mods" };
    let footer_text = format!(
        "{} {} · {wanted} wanted · {unwanted} unwanted",
        rows.len(),
        mod_word
    );
    render_regex_footer(state, frame, footer, &footer_text);
}

/// Colour a waystone modifier by the lowest tier band it can appear in. A mod available at every
/// tier is white; a medium-only mod is yellow; high and highest are red.
pub(in crate::ui) fn waystone_tier_colour(tags: &[String]) -> Color {
    let has = |tag: &str| tags.iter().any(|value| value == tag);
    if has("map_key_low") {
        Color::White
    } else if has("map_key_medium") {
        Color::Yellow
    } else if has("map_key_high") || has("map_key_highest") {
        crate::theme::DANGER
    } else {
        crate::theme::MUTED
    }
}

struct StepperPair {
    min: u8,
    max: u8,
    min_minus: Action,
    min_plus: Action,
    max_minus: Action,
    max_plus: Action,
}

fn render_stepper_pair(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    area: Rect,
    x: u16,
    y: u16,
    pair: StepperPair,
) {
    let mut sx = x;
    sx += draw_stepper(
        frame,
        hits,
        area,
        (sx, y),
        pair.min,
        pair.min_minus,
        pair.min_plus,
    );
    frame.render_widget(
        Paragraph::new("to").style(Style::default().fg(crate::theme::MUTED)),
        Rect::new(sx + 1, y, 2, 1),
    );
    sx += 4;
    let _ = draw_stepper(
        frame,
        hits,
        area,
        (sx, y),
        pair.max,
        pair.max_minus,
        pair.max_plus,
    );
}

pub(super) fn draw_stepper(
    frame: &mut Frame<'_>,
    hits: &mut HitRegistry<Action>,
    area: Rect,
    pos: (u16, u16),
    value: u8,
    minus: Action,
    plus: Action,
) -> u16 {
    let (x, y) = pos;
    let minus_rect = crate::theme::button(frame, area, x, y, "[-]");
    hits.push(minus_rect, minus);
    frame.render_widget(
        Paragraph::new(format!(" {value:<2}")).style(
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(x + 3, y, 3, 1),
    );
    let plus_rect = crate::theme::button(frame, area, x + 7, y, "[+]");
    hits.push(plus_rect, plus);
    10
}

/// Yield fields with the value box on the left: `[ 80] IIR`. The fixed cell keeps the boxes on a
/// grid and makes neighbouring cells independent of how many digits are typed.
fn render_waystone_stat_grid(
    state: &AppState,
    hits: &mut HitRegistry<Action>,
    frame: &mut Frame<'_>,
    start: Rect,
    cell: u16,
    fields: &[(WaystoneNumberField, &str)],
) -> u16 {
    if fields.is_empty() {
        return 0;
    }
    let columns = regex_toggle_grid_columns(start.width, cell);
    if columns == 0 {
        return 0;
    }
    let stride = cell.saturating_add(1);
    for (index, (field, label)) in fields.iter().enumerate() {
        let column = index % columns;
        let row = index / columns;
        let x = start.x + column as u16 * stride;
        let y = start.y + row as u16;
        let focused = state.waystone_number_focus == Some(*field);
        let value = waystone_stat_text(state, *field);
        let boxed = if focused {
            format!("[{:<3}_]", state.waystone_number_input)
        } else if value.is_empty() {
            "[    ]".to_owned()
        } else {
            format!("[{value:>3} ]")
        };
        let text = format!("{boxed} {label}");
        let style = if focused || !value.is_empty() {
            Style::default()
                .fg(crate::theme::ACCENT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(crate::theme::MUTED)
        };
        frame.render_widget(Paragraph::new(text).style(style), Rect::new(x, y, cell, 1));
        hits.push(Rect::new(x, y, 6, 1), Action::WaystoneFocusNumber(*field));
    }
    fields.len().div_ceil(columns) as u16
}

pub(super) fn waystone_stat_text(state: &AppState, field: WaystoneNumberField) -> String {
    match field {
        WaystoneNumberField::ItemRarity => state.waystone_builder.stats.item_rarity.clone(),
        WaystoneNumberField::PackSize => state.waystone_builder.stats.pack_size.clone(),
        WaystoneNumberField::MonsterRarity => state.waystone_builder.stats.monster_rarity.clone(),
        WaystoneNumberField::MonsterEffectiveness => {
            state.waystone_builder.stats.monster_effectiveness.clone()
        }
        WaystoneNumberField::WaystoneDropChance => {
            state.waystone_builder.stats.waystone_drop_chance.clone()
        }
    }
}
