use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::checkout::Vcs;
use crate::config::RepoMatch;
use crate::issue_session::session_label;
use crate::linear::Priority;

use super::app::{
    App, CheckoutPreview, Comments, Compose, Dispatch, DispatchHitbox, Entry, Hitboxes, Mode,
    NoticeKind, PickerHitbox, WorkspaceLoad, describe_checkout, tilde,
};
use super::picker::Picker;
use super::theme;

const ACCENT: Color = theme::BLUE;
const YELLOW: Color = theme::YELLOW;
const DIM: Color = theme::MUTED;
const SESSION: Color = theme::GREEN;
const SELECTED_BG: Color = theme::SELECTED_BG;
const SPINNER: [&str; 4] = ["◐", "◓", "◑", "◒"];
const SESSION_TAG: &str = "● session";

const MAIN_KEYS: &[&str] = &[
    "↵ open",
    "tab workspace",
    "^s status",
    "^t assign",
    "^p priority",
    "^e comment",
    "^n new",
    "^o browser",
    "^f project",
    "^u ^d scroll",
    "^r refresh",
    "esc quit",
];
const DISPATCH_KEYS: &[&str] = &[
    "↵ start",
    "↑↓ agent",
    "tab repo",
    "^w checkout",
    "alt-↵ newline",
    "esc back",
];

pub fn draw(frame: &mut Frame, app: &mut App, frame_count: usize) {
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::TEXT)),
        frame.area(),
    );
    let area = frame.area().inner(Margin::new(1, 0));
    let dispatching = matches!(app.mode, Mode::Dispatch(_));
    let hints = hint_lines(dispatching, area.width);
    let width = area.width.max(1) as usize;
    let notice_lines = app
        .footer_notice()
        .map_or(0, |(_, text)| text.width().max(1).div_ceil(width) as u16);
    let [header, rule, search, hint, _, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(if dispatching { 0 } else { 1 }),
        Constraint::Length(hints.len() as u16),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(notice_lines),
    ])
    .areas(area);
    app.hitboxes = Hitboxes::default();
    app.hitboxes.tabs = draw_header(frame, app, header, frame_count);
    draw_rule(frame, rule);
    frame.render_widget(Paragraph::new(hints), hint);
    draw_footer(frame, app, footer);

    if let Mode::Dispatch(dispatch) = &app.mode {
        let hit = draw_dispatch(frame, app, dispatch, body);
        app.hitboxes.dispatch = hit;
        return;
    }
    draw_search(frame, app, search);
    let rows = list_rows(app);
    let list_height = list_height(rows.len(), body.height);
    let [list, _, rule, detail] = Layout::vertical([
        Constraint::Length(list_height),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(body);
    draw_list(frame, app, &rows, list);
    draw_rule(frame, rule);
    draw_detail(frame, app, detail);
    app.hitboxes.detail = detail;

    match &app.mode {
        Mode::Picker(picker) => app.hitboxes.picker = Some(draw_picker(frame, picker)),
        Mode::Compose(compose) => {
            let title = match &compose.compose {
                Compose::Comment { identifier, .. } => format!(" Comment on {identifier} "),
                Compose::NewIssue { team_key, .. } => format!(" New {team_key} issue "),
            };
            let hint = if compose.sending {
                " sending… "
            } else {
                " ctrl-s send · esc cancel "
            };
            let area = popup(frame.area(), 70, 14);
            frame.render_widget(Clear, area);
            let block = popup_block(title).title_bottom(Line::from(hint).fg(DIM));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            frame.render_widget(&compose.editor, inner);
        }
        Mode::Normal | Mode::Dispatch(_) => {}
    }
}

fn separator() -> Span<'static> {
    Span::styled(" · ", Style::new().fg(DIM))
}

fn draw_rule(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Block::new()
            .borders(Borders::TOP)
            .border_style(Style::new().fg(theme::RULE)),
        area,
    );
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect, frame_count: usize) -> Vec<(Rect, usize)> {
    const GAP: &str = "   ";
    let mut spans = Vec::new();
    let mut tabs = Vec::new();
    let mut x = area.x;
    for (index, workspace) in app.workspaces.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw(GAP));
            x += GAP.len() as u16;
        }
        let status = match &workspace.load {
            WorkspaceLoad::Loading => SPINNER[frame_count % SPINNER.len()].to_owned(),
            WorkspaceLoad::Ready { .. } => app.workspace_issue_count(index).to_string(),
            WorkspaceLoad::Failed(_) => "✕".to_owned(),
        };
        let text = format!("{} {status}", workspace.name);
        let width = text.width() as u16;
        tabs.push((Rect::new(x, area.y, width, 1), index));
        x += width;
        spans.push(if index == app.workspace {
            Span::styled(text, Style::new().fg(ACCENT).bold())
        } else if matches!(workspace.load, WorkspaceLoad::Failed(_)) {
            Span::styled(text, Style::new().fg(theme::RED))
        } else {
            Span::styled(text, Style::new().fg(DIM))
        });
    }
    frame.render_widget(Line::from(spans), area);

    let mut status = Vec::new();
    if app.busy > 0 {
        status.push(Span::styled(
            format!("{} syncing   ", SPINNER[frame_count % SPINNER.len()]),
            Style::new().fg(YELLOW),
        ));
    }
    let live = app
        .entries
        .iter()
        .filter(|e| e.workspace == app.workspace && app.session_for(&e.issue).is_some())
        .count();
    if live > 0 {
        status.push(Span::styled("● ", Style::new().fg(SESSION)));
        status.push(Span::styled(
            format!(
                "{live} {}   ",
                if live == 1 { "session" } else { "sessions" }
            ),
            Style::new().fg(SESSION),
        ));
    }
    status.push(Span::styled("linrex", Style::new().fg(theme::TEXT).bold()));
    frame.render_widget(Line::from(status).right_aligned(), area);
    tabs
}

fn draw_search(frame: &mut Frame, app: &App, area: Rect) {
    let prompt = Span::styled("› ", Style::new().fg(ACCENT).bold());
    let caret = Span::styled("▏", Style::new().fg(ACCENT));
    let line = if app.query.is_empty() {
        Line::from(vec![
            prompt,
            caret,
            Span::styled("search your issues", Style::new().fg(theme::SUBTLE)),
        ])
    } else {
        Line::from(vec![prompt, Span::raw(app.query.clone()), caret])
    };
    frame.render_widget(line, area);
    let scope = match &app.project {
        Some(project) => Span::styled(project.clone(), Style::new().fg(YELLOW)),
        None => Span::styled("all projects", Style::new().fg(DIM)),
    };
    let count = Span::styled(
        format!(
            "{}/{}",
            app.visible.len(),
            app.workspace_issue_count(app.workspace)
        ),
        Style::new().fg(DIM),
    );
    frame.render_widget(
        Line::from(vec![scope, separator(), count]).right_aligned(),
        area,
    );
}

fn hint_lines(dispatching: bool, width: u16) -> Vec<Line<'static>> {
    let keys = if dispatching {
        DISPATCH_KEYS
    } else {
        MAIN_KEYS
    };
    let width = width.max(1) as usize;
    let mut lines: Vec<Vec<Span<'static>>> = Vec::new();
    let mut used = 0;
    for key in keys {
        let key_width = key.width();
        match lines.last_mut() {
            Some(line) if used + 3 + key_width <= width => {
                line.push(separator());
                line.push(Span::styled(*key, Style::new().fg(DIM)));
                used += 3 + key_width;
            }
            _ => {
                lines.push(vec![Span::styled(*key, Style::new().fg(DIM))]);
                used = key_width;
            }
        }
    }
    lines.into_iter().map(Line::from).collect()
}

enum ListRow {
    Group {
        name: String,
        count: usize,
        color: Color,
    },
    Gap,
    Issue(usize),
}

fn list_rows(app: &App) -> Vec<ListRow> {
    if app.is_searching() {
        return (0..app.visible.len()).map(ListRow::Issue).collect();
    }
    let state = |index: usize| &app.entries[index].issue.state;
    let mut rows = Vec::new();
    let mut position = 0;
    for group in app
        .visible
        .chunk_by(|&a, &b| state(a).name == state(b).name)
    {
        if position > 0 {
            rows.push(ListRow::Gap);
        }
        let first = state(group[0]);
        rows.push(ListRow::Group {
            name: first.name.clone(),
            count: group.len(),
            color: theme::status_color(&first.color),
        });
        rows.extend((position..position + group.len()).map(ListRow::Issue));
        position += group.len();
    }
    rows
}

fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return format!("{text}{}", " ".repeat(width - text.width()));
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    if width > 0 {
        out.push('…');
        used += 1;
    }
    out + &" ".repeat(width.saturating_sub(used))
}

fn draw_list(frame: &mut Frame, app: &mut App, rows: &[ListRow], area: Rect) {
    app.hitboxes.list = area;
    if app.visible.is_empty() {
        let message = if matches!(app.workspaces[app.workspace].load, WorkspaceLoad::Loading) {
            "Loading your issues…"
        } else if !app.query.is_empty() || app.project.is_some() {
            "No issues match"
        } else {
            "No open issues assigned to you"
        };
        frame.render_widget(Line::from(format!("  {message}")).fg(DIM), area);
        return;
    }

    let height = area.height as usize;
    let selected_row = app.selected.and_then(|s| {
        rows.iter()
            .position(|r| matches!(r, ListRow::Issue(i) if *i == s))
    });
    let mut offset = app.list_offset.min(rows.len().saturating_sub(height));
    if let Some(row) = selected_row {
        if row < offset {
            offset = row;
        } else if row >= offset + height {
            offset = row + 1 - height;
        }
        if offset == row && row > 0 && height > 1 && matches!(rows[row - 1], ListRow::Group { .. })
        {
            offset -= 1;
        }
    }
    app.list_offset = offset;

    let searching = app.is_searching();
    let issues = || app.visible.iter().map(|&i| &app.entries[i]);
    let column = |text: fn(&Entry) -> Option<&str>, max: usize| {
        issues()
            .filter_map(text)
            .map(str::width)
            .max()
            .unwrap_or(0)
            .min(max)
    };
    let id_width = column(|e| Some(&e.issue.identifier), 12);
    let state_width = if searching {
        column(|e| Some(&e.issue.state.name), 14)
    } else {
        0
    };
    let project_width = if area.width >= 90 {
        column(|e| e.issue.project.as_deref(), 20)
    } else {
        0
    };
    let session_width =
        if issues().any(|e| app.is_starting(e) || app.session_for(&e.issue).is_some()) {
            SESSION_TAG.width()
        } else {
            0
        };
    let trailing: usize = [state_width, project_width, session_width]
        .iter()
        .filter(|&&w| w > 0)
        .map(|w| w + 2)
        .sum();
    let title_width = (area.width as usize).saturating_sub(2 + id_width + 1 + 2 + 1 + trailing);

    app.hitboxes.list_rows = rows
        .iter()
        .skip(offset)
        .take(height)
        .map(|row| match row {
            ListRow::Issue(index) => Some(*index),
            ListRow::Group { .. } | ListRow::Gap => None,
        })
        .collect();

    for (y, row) in rows.iter().skip(offset).take(height).enumerate() {
        let rect = Rect::new(area.x, area.y + y as u16, area.width, 1);
        let line = match row {
            ListRow::Gap => continue,
            ListRow::Group { name, count, color } => Line::from(vec![
                Span::raw("  "),
                Span::styled(name.clone(), Style::new().fg(*color).bold()),
                Span::styled(format!(" {count}"), Style::new().fg(DIM)),
            ]),
            &ListRow::Issue(index) => {
                let entry = &app.entries[app.visible[index]];
                let issue = &entry.issue;
                let selected = app.selected == Some(index);
                if selected {
                    frame
                        .buffer_mut()
                        .set_style(rect, Style::new().bg(SELECTED_BG));
                }
                let mut spans = vec![
                    Span::styled(
                        if selected { "› " } else { "  " },
                        Style::new().fg(ACCENT).bold(),
                    ),
                    Span::styled(
                        fit(&issue.identifier, id_width),
                        Style::new().fg(if selected { theme::TEXT } else { DIM }),
                    ),
                    Span::raw(" "),
                    priority_span(issue.priority),
                    Span::raw(" "),
                    Span::styled(
                        fit(&issue.title, title_width),
                        if selected {
                            Style::new().fg(theme::TEXT).bold()
                        } else {
                            Style::new().fg(theme::TEXT)
                        },
                    ),
                ];
                if state_width > 0 {
                    spans.push(Span::raw("  "));
                    spans.push(Span::styled(
                        fit(&issue.state.name, state_width),
                        Style::new().fg(theme::status_color(&issue.state.color)),
                    ));
                }
                if project_width > 0 {
                    spans.push(Span::raw("  "));
                    spans.push(Span::styled(
                        fit(issue.project.as_deref().unwrap_or(""), project_width),
                        Style::new().fg(DIM),
                    ));
                }
                if session_width > 0 {
                    spans.push(Span::raw("  "));
                    spans.push(if app.is_starting(entry) {
                        Span::styled("… starting", Style::new().fg(ACCENT))
                    } else if app.session_for(issue).is_some() {
                        Span::styled(SESSION_TAG, Style::new().fg(SESSION))
                    } else {
                        Span::raw("")
                    });
                }
                Line::from(spans)
            }
        };
        frame.render_widget(line, rect);
    }
}

fn draw_detail(frame: &mut Frame, app: &App, area: Rect) {
    let Some(entry) = app.selected() else {
        let workspace = &app.workspaces[app.workspace];
        if let WorkspaceLoad::Failed(error) = &workspace.load {
            frame.render_widget(
                Paragraph::new(Line::from(format!("{}: {error}", workspace.name)).fg(theme::RED))
                    .wrap(Wrap { trim: false }),
                area,
            );
        }
        return;
    };
    frame.render_widget(
        Paragraph::new(detail_text(app, entry))
            .wrap(Wrap { trim: false })
            .scroll((app.detail_scroll, 0)),
        area,
    );
}

fn meta_line(entry: &Entry) -> Line<'static> {
    let issue = &entry.issue;
    let mut spans = vec![
        Span::styled(issue.identifier.clone(), Style::new().fg(DIM)),
        separator(),
        Span::styled(
            issue.state.name.clone(),
            Style::new().fg(theme::status_color(&issue.state.color)),
        ),
        separator(),
        Span::styled(issue.priority.label(), Style::new().fg(DIM)),
        separator(),
        Span::styled(
            issue
                .assignee
                .as_ref()
                .map_or("Unassigned".into(), |a| a.display_name.clone()),
            Style::new().fg(DIM),
        ),
        separator(),
        Span::styled(issue.team.key.clone(), Style::new().fg(DIM)),
    ];
    if let Some(project) = &issue.project {
        spans.push(separator());
        spans.push(Span::styled(project.clone(), Style::new().fg(YELLOW)));
    }
    Line::from(spans)
}

fn detail_text(app: &App, entry: &Entry) -> Text<'static> {
    let issue = &entry.issue;
    let mut lines = vec![
        Line::from(issue.title.clone()).fg(theme::TEXT).bold(),
        meta_line(entry),
    ];
    if !issue.labels.is_empty() {
        let tags: Vec<String> = issue.labels.iter().map(|l| format!("#{l}")).collect();
        lines.push(Line::from(tags.join(" ")).fg(theme::PURPLE));
    }
    lines.push(session_line(app, entry));
    lines.push(Line::default());
    match &issue.description {
        Some(description) => lines.extend(markdown_lines(description)),
        None => lines.push(Line::from("No description").fg(DIM)),
    }
    lines.push(Line::default());
    match app.comments.get(&entry.key()) {
        Some(Comments::Loaded(comments)) if comments.is_empty() => {}
        Some(Comments::Loaded(comments)) => {
            lines.push(Line::from(vec![
                Span::raw("Comments").bold(),
                Span::styled(format!(" {}", comments.len()), Style::new().fg(DIM)),
            ]));
            for comment in comments {
                lines.push(Line::default());
                lines.push(Line::from(vec![
                    Span::raw(
                        comment
                            .user
                            .as_ref()
                            .map_or("Unknown".into(), |u| u.display_name.clone()),
                    )
                    .bold(),
                    Span::raw(format!(
                        "  {}",
                        comment.created_at.get(..10).unwrap_or(&comment.created_at)
                    ))
                    .fg(DIM),
                ]));
                lines.extend(markdown_lines(&comment.body));
            }
        }
        Some(Comments::Failed(error)) => {
            lines.push(Line::from(format!("Comments: {error}")).fg(theme::RED))
        }
        Some(Comments::Loading) | None => lines.push(Line::from("Loading comments…").fg(DIM)),
    }
    Text::from(lines)
}

fn session_line(app: &App, entry: &Entry) -> Line<'static> {
    if let Some(session) = app.session_for(&entry.issue) {
        return Line::from(vec![
            Span::styled("● ", Style::new().fg(SESSION)),
            Span::styled(session.label.clone(), Style::new().fg(SESSION)),
            Span::styled("  ↵ switches to it", Style::new().fg(DIM)),
        ]);
    }
    let checkout = match &app.checkout_preview {
        Some(CheckoutPreview { key, text }) if *key == entry.key() => text.clone(),
        _ => match app.repo_match(entry) {
            RepoMatch::One(_) => "…".into(),
            RepoMatch::Ambiguous(repos) => format!("{} matching repos", repos.len()),
            RepoMatch::Unmapped => format!("team {} has no mapped repo", entry.issue.team.key),
        },
    };
    Line::from(vec![
        Span::styled("○ no session", Style::new().fg(DIM)),
        Span::styled(format!("  ↵ starts one · {checkout}"), Style::new().fg(DIM)),
    ])
}

fn popup_block(title: String) -> Block<'static> {
    Block::bordered()
        .style(Style::new().bg(theme::POPUP_BG).fg(theme::TEXT))
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::RULE))
        .title(Line::from(title).fg(ACCENT).bold())
}

fn draw_dispatch(
    frame: &mut Frame,
    app: &App,
    dispatch: &Dispatch,
    area: Rect,
) -> Option<DispatchHitbox> {
    let entry = app.entry(&dispatch.target)?;
    let issue = &entry.issue;
    let label_style = Style::new().fg(DIM);
    let label = |text: &str| Span::styled(format!("{text:<10}"), label_style);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!("{} ", issue.identifier), Style::new().fg(DIM)),
            Span::raw(issue.title.clone()).bold(),
        ]),
        Line::from(vec![
            label("Session"),
            Span::raw(session_label(issue)),
            Span::styled("  new Rex session", Style::new().fg(DIM)),
        ]),
        Line::default(),
    ];
    let agents_line_index = lines.len() as u16;
    for (index, agent) in app.agents().iter().enumerate() {
        let chosen = index == dispatch.agent;
        lines.push(Line::from(vec![
            if index == 0 {
                label("Agent")
            } else {
                label("")
            },
            Span::styled(if chosen { "› " } else { "  " }, Style::new().fg(ACCENT)),
            Span::styled(
                format!("{:<18}", agent.name),
                if chosen {
                    Style::new().fg(ACCENT).bold()
                } else {
                    Style::new()
                },
            ),
            Span::styled(agent.command.join(" "), Style::new().fg(DIM)),
        ]));
    }
    lines.push(Line::default());
    let repo = dispatch.repo();
    let mut repo_line = vec![label("Repo"), Span::raw(tilde(&repo.path))];
    if dispatch.repos.len() > 1 {
        repo_line.push(Span::styled(
            format!(
                "  {}/{} · tab for next",
                dispatch.repo + 1,
                dispatch.repos.len()
            ),
            Style::new().fg(DIM),
        ));
    }
    let repo_line_index = lines.len() as u16;
    lines.push(Line::from(repo_line));
    if repo.vcs() == Vcs::None {
        lines.push(Line::from(vec![
            label("Checkout"),
            Span::styled("plain folder, shared by all issues", Style::new().fg(DIM)),
        ]));
    } else {
        lines.push(Line::from(vec![
            label("Checkout"),
            Span::styled(
                if dispatch.per_issue_checkout {
                    "[x] "
                } else {
                    "[ ] "
                },
                Style::new().fg(ACCENT),
            ),
            Span::raw(format!(
                "per-issue {}",
                match repo.vcs() {
                    Vcs::Jj => "jj workspace",
                    Vcs::Command => "workspace",
                    Vcs::Git | Vcs::None => "git worktree",
                }
            )),
            Span::styled("  ^w toggles", Style::new().fg(DIM)),
        ]));
        lines.push(Line::from(vec![
            label(""),
            Span::styled(
                match &dispatch.checkout {
                    None => "    …".into(),
                    Some(checkout) if dispatch.per_issue_checkout => {
                        format!("    {}", describe_checkout(checkout))
                    }
                    Some(checkout) => format!("    {} · main checkout", tilde(&checkout.path)),
                },
                Style::new().fg(DIM),
            ),
        ]));
        if repo.vcs() == Vcs::Command
            && dispatch.per_issue_checkout
            && dispatch.checkout.as_ref().is_some_and(|c| c.created)
        {
            lines.push(Line::from(vec![
                label(""),
                Span::styled(
                    format!("    created in the session by {}", repo.create.join(" ")),
                    Style::new().fg(DIM),
                ),
            ]));
        }
    }
    if app.moves_to_started() && issue.state.kind.is_not_started() {
        lines.push(Line::from(vec![
            label("Status"),
            Span::raw(format!("{} → first started state", issue.state.name)),
        ]));
    }
    let info_height = lines.len() as u16 + 1;
    let [info, notes] =
        Layout::vertical([Constraint::Length(info_height), Constraint::Min(3)]).areas(area);
    frame.render_widget(Paragraph::new(lines), info);
    let block = popup_block(" Notes for the agent (optional) ".into());
    let inner = block.inner(notes);
    frame.render_widget(block, notes);
    frame.render_widget(&dispatch.notes, inner);
    let row = |line: u16, height: u16| Rect::new(info.x, info.y + line, info.width, height);
    Some(DispatchHitbox {
        agents: row(agents_line_index, app.agents().len() as u16),
        repo: row(repo_line_index, 1),
        checkout: row(repo_line_index + 1, 2),
    })
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let Some((kind, text)) = app.footer_notice() else {
        return;
    };
    let color = match kind {
        NoticeKind::Info => theme::MUTED,
        NoticeKind::Error => theme::RED,
    };
    frame.render_widget(
        Paragraph::new(Line::from(text.to_owned()).fg(color)).wrap(Wrap { trim: false }),
        area,
    );
}

fn priority_span(priority: Priority) -> Span<'static> {
    match priority {
        Priority::Urgent => Span::styled("!!", Style::new().fg(theme::RED).bold()),
        Priority::High => Span::styled("▲ ", Style::new().fg(theme::ORANGE)),
        Priority::Medium => Span::styled("■ ", Style::new().fg(theme::SUBTLE)),
        Priority::Low => Span::styled("▼ ", Style::new().fg(theme::SUBTLE)),
        Priority::None => Span::styled("  ", Style::new()),
    }
}
fn markdown_lines(text: &str) -> Vec<Line<'static>> {
    let mut in_code = false;
    text.lines()
        .map(|line| {
            if line.trim_start().starts_with("```") {
                in_code = !in_code;
                return Line::from(line.to_owned()).fg(DIM);
            }
            if in_code {
                return Line::from(line.to_owned()).fg(theme::GREEN);
            }
            if line.starts_with('#') {
                return Line::from(line.trim_start_matches('#').trim().to_owned())
                    .fg(theme::BLUE)
                    .bold();
            }
            if let Some(rest) = line
                .trim_start()
                .strip_prefix("- ")
                .or(line.trim_start().strip_prefix("* "))
            {
                let indent = line.len() - line.trim_start().len();
                return Line::from(format!("{}• {rest}", " ".repeat(indent)));
            }
            Line::from(line.to_owned())
        })
        .collect()
}
fn list_height(rows: usize, body_height: u16) -> u16 {
    let cap = (u32::from(body_height) * 60 / 100).max(4) as u16;
    u16::try_from(rows).unwrap_or(u16::MAX).clamp(4, cap)
}
fn popup(area: Rect, width: u16, height: u16) -> Rect {
    let [area] = Layout::horizontal([Constraint::Length(width.min(area.width))])
        .flex(Flex::Center)
        .areas(area);
    let [area] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    area
}
fn draw_picker(frame: &mut Frame, picker: &Picker) -> PickerHitbox {
    let matches = picker.matches();
    let height = (matches.len() as u16 + 4).clamp(6, 20);
    let area = popup(frame.area(), 60, height);
    frame.render_widget(Clear, area);
    let block = popup_block(format!(" {} ", picker.title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [query, list] = Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(inner);
    frame.render_widget(
        Line::from(vec![
            Span::raw("› ").fg(ACCENT),
            Span::raw(picker.query.clone()),
            Span::raw("▏").fg(ACCENT),
        ]),
        query,
    );
    let items: Vec<ListItem> = matches
        .iter()
        .map(|item| {
            let label_style = item.color.map_or(Style::new(), |c| Style::new().fg(c));
            ListItem::new(Line::from(vec![
                Span::styled(if item.current { "● " } else { "  " }, label_style),
                Span::styled(item.label.clone(), label_style),
                Span::raw(format!("  {}", item.hint)).fg(DIM),
            ]))
        })
        .collect();
    let mut state = ListState::default().with_selected(Some(picker.selected));
    frame.render_stateful_widget(
        List::new(items).highlight_style(Style::new().bg(SELECTED_BG).fg(theme::TEXT).bold()),
        list,
        &mut state,
    );
    PickerHitbox {
        popup: area,
        list,
        offset: state.offset(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_height_stays_within_bounds_on_any_terminal() {
        assert_eq!(list_height(0, 0), 4);
        assert_eq!(list_height(0, 3), 4);
        assert_eq!(list_height(2, 40), 4);
        assert_eq!(list_height(9, 40), 9);
        assert_eq!(list_height(100, 40), 24);
        assert_eq!(
            list_height(usize::MAX, u16::MAX),
            (u32::from(u16::MAX) * 60 / 100) as u16
        );
    }
}
