//! The menu: the commands on the left (recent ones first, then by group,
//! or ranked by the filter), the picked one's options on the right.

use crate::fuzzy;
use crate::manifest::{Command, Field, State};
use crate::theme::Palette;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

/// two panes from this width, one above the other below it
const WIDE: u16 = 90;

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Head(&'static str, String),
    Gap,
    /// a command, with the filter's matches in its name
    Cmd(usize, Vec<usize>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    List,
    Options,
}

pub struct App {
    pub cmds: Vec<Command>,
    recent: Vec<String>,
    pal: Palette,
    filter: String,
    rows: Vec<Row>,
    /// the picked row (always a command, when there is one)
    sel: usize,
    /// the list's first row on screen
    top: usize,
    focus: Focus,
    /// the field picked in the options
    opt: usize,
    confirm: Option<String>,
    message: Option<(String, bool)>,
    /// the command to run once the menu closes
    pub chosen: Option<usize>,
    done: bool,
}

impl App {
    pub fn new(cmds: Vec<Command>, recent: Vec<String>, pal: Palette) -> App {
        let mut app = App {
            cmds,
            recent,
            pal,
            filter: String::new(),
            rows: Vec::new(),
            sel: 0,
            top: 0,
            focus: Focus::List,
            opt: 0,
            confirm: None,
            message: None,
            chosen: None,
            done: false,
        };
        app.refilter();
        app
    }

    pub fn run(&mut self, term: &mut DefaultTerminal) -> std::io::Result<()> {
        while !self.done {
            term.draw(|f| self.draw(f))?;
            if let Event::Key(k) = event::read()?
                && k.kind != KeyEventKind::Release
            {
                self.key(k);
            }
        }
        Ok(())
    }

    fn refilter(&mut self) {
        self.rows.clear();
        if self.filter.trim().is_empty() {
            let recent: Vec<usize> = self
                .recent
                .iter()
                .filter_map(|n| self.cmds.iter().position(|c| &c.name == n))
                .collect();
            if !recent.is_empty() {
                self.rows.push(Row::Head("recent", String::new()));
                self.rows.extend(recent.into_iter().map(|i| Row::Cmd(i, Vec::new())));
            }
            let mut group = None;
            for (i, c) in self.cmds.iter().enumerate() {
                if group != Some(&c.group) {
                    if !self.rows.is_empty() {
                        self.rows.push(Row::Gap);
                    }
                    self.rows.push(Row::Head("", c.group.clone()));
                    group = Some(&c.group);
                }
                self.rows.push(Row::Cmd(i, Vec::new()));
            }
        } else {
            let mut hits: Vec<(i32, usize, Vec<usize>)> = self
                .cmds
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    // fuzzy in the name, or every word in the description
                    if let Some((s, p)) = fuzzy::score(&self.filter, &c.name) {
                        return Some((s + 1000, i, p));
                    }
                    let desc = c.desc.to_lowercase();
                    let words = self.filter.split_whitespace();
                    words.clone().all(|w| desc.contains(&w.to_lowercase())).then(|| (0, i, Vec::new()))
                })
                .collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            self.rows.extend(hits.into_iter().map(|(_, i, p)| Row::Cmd(i, p)));
        }
        self.sel = self.rows.iter().position(|r| matches!(r, Row::Cmd(..))).unwrap_or(0);
        self.top = 0;
    }

    fn selected(&self) -> Option<usize> {
        match self.rows.get(self.sel) {
            Some(Row::Cmd(i, _)) => Some(*i),
            _ => None,
        }
    }

    fn step(&mut self, down: bool) {
        let mut i = self.sel;
        loop {
            i = if down { i + 1 } else { i.wrapping_sub(1) };
            match self.rows.get(i) {
                None => return,
                Some(Row::Cmd(..)) => {
                    self.sel = i;
                    return;
                }
                Some(_) => {}
            }
        }
    }

    /// the options that can be picked (not hidden by the choice)
    fn shown_fields(&self) -> Vec<usize> {
        let Some(c) = self.selected() else { return Vec::new() };
        let st = self.cmds[c].states();
        (0..st.len()).filter(|&i| st[i] != State::Hidden).collect()
    }

    pub fn key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        self.message = None;
        if ctrl && k.code == KeyCode::Char('c') {
            self.done = true;
            return;
        }
        if self.confirm.is_some() {
            self.confirm = None;
            // y only, so a second enter can't run it unread
            if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                self.chosen = self.selected();
                self.done = true;
            }
            return;
        }
        if k.code == KeyCode::Enter {
            self.start();
            return;
        }
        match self.focus {
            Focus::List => self.list_key(k, ctrl),
            Focus::Options => self.options_key(k, ctrl),
        }
    }

    fn start(&mut self) {
        let Some(c) = self.selected() else { return };
        let cmd = &self.cmds[c];
        if let Some(i) = cmd.missing() {
            let label = match &cmd.fields[i] {
                Field::Text { label, .. } => label.clone(),
                _ => String::new(),
            };
            self.focus = Focus::Options;
            self.opt = i;
            self.message = Some((format!("{} needs a {label}", cmd.name), true));
            return;
        }
        // a later text filled in while an earlier one is empty
        let st = cmd.states();
        let waiting = (0..st.len()).find(|&i| {
            st[i] == State::Blocked && matches!(&cmd.fields[i], Field::Text { value, .. } if !value.trim().is_empty())
        });
        if let Some(i) = waiting {
            let first = cmd.blocked_by(i).unwrap_or_default();
            self.opt = (0..i).find(|&j| matches!(&cmd.fields[j], Field::Text { label, .. } if *label == first)).unwrap_or(i);
            self.focus = Focus::Options;
            self.message = Some((format!("fill in {first} first, or clear the one after it"), true));
            return;
        }
        match cmd.asks() {
            Some(q) => self.confirm = Some(q),
            None => {
                self.chosen = Some(c);
                self.done = true;
            }
        }
    }

    fn list_key(&mut self, k: KeyEvent, ctrl: bool) {
        match k.code {
            KeyCode::Up => self.step(false),
            KeyCode::Down => self.step(true),
            KeyCode::Char('p') if ctrl => self.step(false),
            KeyCode::Char('n') if ctrl => self.step(true),
            KeyCode::PageUp | KeyCode::PageDown => {
                for _ in 0..8 {
                    self.step(k.code == KeyCode::PageDown);
                }
            }
            KeyCode::Tab | KeyCode::Right => match self.shown_fields().first() {
                Some(&i) => {
                    self.focus = Focus::Options;
                    self.opt = i;
                }
                None if k.code == KeyCode::Tab => {
                    let name = self.selected().map(|c| self.cmds[c].name.clone()).unwrap_or_default();
                    self.message = Some((format!("{name} has no options: enter runs it"), false));
                }
                None => {}
            },
            KeyCode::Esc if !self.filter.is_empty() => {
                self.filter.clear();
                self.refilter();
            }
            KeyCode::Esc => self.done = true,
            KeyCode::Backspace => {
                self.filter.pop();
                self.refilter();
            }
            KeyCode::Char('u') if ctrl => {
                self.filter.clear();
                self.refilter();
            }
            KeyCode::Char(ch) if !ctrl => {
                self.filter.push(ch);
                self.refilter();
            }
            _ => {}
        }
    }

    fn options_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(c) = self.selected() else {
            self.focus = Focus::List;
            return;
        };
        let shown = self.shown_fields();
        let pos = shown.iter().position(|&i| i == self.opt).unwrap_or(0);
        match k.code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => self.focus = Focus::List,
            KeyCode::Up if pos > 0 => self.opt = shown[pos - 1],
            KeyCode::Down if pos + 1 < shown.len() => self.opt = shown[pos + 1],
            KeyCode::Up | KeyCode::Down => {}
            _ => match &mut self.cmds[c].fields[self.opt] {
                Field::Flag { on, .. } => {
                    if matches!(k.code, KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right) {
                        *on = !*on;
                    }
                }
                Field::Choice { options, sel, .. } => {
                    let n = options.len().max(1);
                    match k.code {
                        KeyCode::Left => *sel = (*sel + n - 1) % n,
                        KeyCode::Right | KeyCode::Char(' ') => *sel = (*sel + 1) % n,
                        _ => {}
                    }
                }
                Field::Text { value, .. } => match k.code {
                    KeyCode::Backspace => {
                        value.pop();
                    }
                    KeyCode::Char('u') if ctrl => value.clear(),
                    KeyCode::Char('w') if ctrl => {
                        let keep = value.trim_end().rfind(' ').map_or(0, |i| i + 1);
                        value.truncate(keep);
                    }
                    KeyCode::Char(ch) if !ctrl => value.push(ch),
                    _ => {}
                },
            },
        }
    }

    pub fn draw(&mut self, f: &mut ratatui::Frame) {
        let [main, hints] = Layout::vertical([Constraint::Min(4), Constraint::Length(1)]).areas(f.area());
        let wide = main.width >= WIDE;
        // the list as wide as its longest line, up to half
        let name_w = self.cmds.iter().map(|c| c.name.chars().count()).max().unwrap_or(0);
        let desc_w = self.cmds.iter().map(|c| c.desc.chars().count()).max().unwrap_or(0);
        let lw = ((name_w + desc_w + 8) as u16).clamp(36, (main.width / 2).max(36));
        let detail = self.details(if wide { main.width - lw } else { main.width }.saturating_sub(2));
        let (list, right) = if wide {
            let [l, r] = Layout::horizontal([Constraint::Length(lw), Constraint::Min(30)]).areas(main);
            (l, r)
        } else {
            let dh = (detail.0.len() as u16 + 2).min(main.height.saturating_sub(8)).max(6);
            let [l, r] = Layout::vertical([Constraint::Min(5), Constraint::Length(dh)]).areas(main);
            (l, r)
        };
        self.draw_list(f, list);
        self.draw_details(f, right, detail);
        self.draw_hints(f, hints);
        if let Some(q) = self.confirm.clone() {
            self.draw_confirm(f, &q);
        }
    }

    fn block(&self, title: &str, focused: bool) -> Block<'static> {
        let p = &self.pal;
        let t = if focused { Style::new().fg(p.accent).add_modifier(Modifier::BOLD) } else { Style::new().fg(p.muted) };
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(if focused { p.muted } else { p.surface }))
            .title_top(Line::from(Span::styled(format!(" {title} "), t)))
    }

    /// a section's name with a rule after it, to `w` columns
    fn head(&self, name: &str, w: usize) -> Line<'static> {
        let p = &self.pal;
        let rule = w.saturating_sub(name.chars().count() + 3);
        Line::from(vec![
            Span::styled(format!(" {name} "), Style::new().fg(p.muted).add_modifier(Modifier::BOLD)),
            Span::styled("─".repeat(rule), Style::new().fg(p.surface)),
        ])
    }

    fn draw_list(&mut self, f: &mut ratatui::Frame, area: Rect) {
        let p = self.pal.clone();
        let block = self.block("nx", self.focus == Focus::List);
        let inner = block.inner(area);
        f.render_widget(block, area);
        if inner.height < 2 {
            return;
        }
        let [prompt, _, rows] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(1)]).areas(inner);

        // the filter
        let mut spans = vec![Span::styled(" ➜ ", Style::new().fg(p.accent).add_modifier(Modifier::BOLD))];
        if self.filter.is_empty() {
            spans.push(Span::styled("type to filter", Style::new().fg(p.muted).add_modifier(Modifier::ITALIC)));
        } else {
            spans.push(Span::styled(self.filter.clone(), Style::new().fg(p.bright)));
        }
        let typed = Line::from(spans.clone()).width() as u16;
        f.render_widget(Paragraph::new(Line::from(spans)), prompt);
        if !self.filter.is_empty() {
            let n = self.rows.iter().filter(|r| matches!(r, Row::Cmd(..))).count();
            f.render_widget(
                Paragraph::new(Span::styled(format!("{n}/{} ", self.cmds.len()), Style::new().fg(p.muted)))
                    .right_aligned(),
                prompt,
            );
        }
        if self.focus == Focus::List && self.confirm.is_none() {
            let x = if self.filter.is_empty() { prompt.x + 3 } else { prompt.x + typed };
            f.set_cursor_position(Position::new(x.min(prompt.right().saturating_sub(1)), prompt.y));
        }

        // the commands
        let h = rows.height as usize;
        if self.sel < self.top {
            // show the section's name above it too
            self.top = self.sel.saturating_sub(usize::from(self.sel > 0 && matches!(self.rows[self.sel - 1], Row::Head(..))));
        } else if self.sel >= self.top + h {
            self.top = self.sel + 1 - h;
        }
        let w = rows.width as usize;
        let name_w = self.cmds.iter().map(|c| c.name.chars().count()).max().unwrap_or(0);
        let mut lines = Vec::new();
        if self.rows.is_empty() {
            lines.push(Line::from(Span::styled("  nothing matches", Style::new().fg(p.muted))));
        }
        for (r, row) in self.rows.iter().enumerate().skip(self.top).take(h) {
            lines.push(match row {
                Row::Gap => Line::from(""),
                Row::Head(name, group) => self.head(if group.is_empty() { name } else { group }, w),
                Row::Cmd(i, hits) => {
                    let c = &self.cmds[*i];
                    let on = r == self.sel;
                    let bg = if on { Style::new().bg(p.surface) } else { Style::new() };
                    let name_style = if on { bg.fg(p.bright).add_modifier(Modifier::BOLD) } else { bg.fg(p.fg) };
                    let mut spans = vec![Span::styled(if on { " › " } else { "   " }, bg.fg(p.accent))];
                    for (n, ch) in c.name.chars().enumerate() {
                        let st = if hits.contains(&n) { bg.fg(p.accent).add_modifier(Modifier::BOLD) } else { name_style };
                        spans.push(Span::styled(ch.to_string(), st));
                    }
                    let pad = name_w - c.name.chars().count() + 2;
                    spans.push(Span::styled(" ".repeat(pad), bg));
                    let room = w.saturating_sub(3 + name_w + 2 + 1);
                    spans.push(Span::styled(fit(&c.desc, room), bg.fg(if on { p.fg } else { p.muted })));
                    fill(Line::from(spans).style(bg), w, on)
                }
            });
        }
        f.render_widget(Paragraph::new(lines), rows);
    }

    /// the picked command's page, the picked option's line, and the
    /// cursor's column when it's a text to type in
    fn details(&self, w: u16) -> (Vec<Line<'static>>, Option<(usize, Option<usize>)>) {
        let p = &self.pal;
        let w = w as usize;
        let Some(ci) = self.selected() else {
            return (vec![Line::from(Span::styled(" esc clears the filter", Style::new().fg(p.muted)))], None);
        };
        let c = &self.cmds[ci];
        let mut l = vec![Line::from(Span::styled(
            format!(" {}", c.desc),
            Style::new().fg(p.bright).add_modifier(Modifier::BOLD),
        ))];
        for part in wrap(&c.note, w.saturating_sub(1)) {
            l.push(Line::from(Span::styled(format!(" {part}"), Style::new().fg(p.muted))));
        }
        let mut cursor = None;
        if !c.fields.is_empty() {
            l.push(Line::from(""));
            l.push(self.head("options", w));
            let st = c.states();
            let key_w = c
                .fields
                .iter()
                .map(|f| match f {
                    Field::Flag { value, .. } => value.chars().count(),
                    Field::Text { label, .. } | Field::Choice { label, .. } => label.chars().count(),
                })
                .max()
                .unwrap_or(0)
                + 2;
            let focused = self.focus == Focus::Options;
            for (i, f) in c.fields.iter().enumerate() {
                if st[i] == State::Hidden {
                    continue;
                }
                let on = focused && i == self.opt;
                if on {
                    cursor = Some((l.len(), None));
                }
                let bg = if on { Style::new().bg(p.surface) } else { Style::new() };
                let key = |s: &str| {
                    vec![
                        Span::styled(if on { " › " } else { "   " }, bg.fg(p.accent)),
                        Span::styled(format!("{s:<key_w$}"), bg.fg(if on { p.bright } else { p.fg })),
                    ]
                };
                match f {
                    Field::Flag { value, desc, on: set } => {
                        let mut s = key(value);
                        s.push(if *set {
                            Span::styled("[x] ", bg.fg(p.green).add_modifier(Modifier::BOLD))
                        } else {
                            Span::styled("[ ] ", bg.fg(p.muted))
                        });
                        s.push(Span::styled(desc.clone(), bg.fg(if *set { p.fg } else { p.muted })));
                        l.push(fill(Line::from(s).style(bg), w, on));
                    }
                    Field::Choice { label, options, sel } => {
                        let mut s = key(label);
                        for (n, o) in options.iter().enumerate() {
                            if n > 0 {
                                s.push(Span::styled(" ", bg));
                            }
                            s.push(if n == *sel {
                                Span::styled(
                                    format!(" {} ", o.label),
                                    Style::new().bg(p.accent).fg(p.on_accent).add_modifier(Modifier::BOLD),
                                )
                            } else {
                                Span::styled(format!(" {} ", o.label), bg.fg(p.muted))
                            });
                        }
                        l.push(fill(Line::from(s).style(bg), w, on));
                        if let Some(o) = options.get(*sel) {
                            let indent = " ".repeat(3 + key_w);
                            for part in wrap(&o.desc, w.saturating_sub(4 + key_w)) {
                                l.push(fill(Line::from(Span::styled(format!("{indent} {part}"), bg.fg(p.muted))).style(bg), w, on));
                            }
                        }
                    }
                    Field::Text { label, placeholder, value, .. } => {
                        let mut s = key(label);
                        let col = 3 + key_w;
                        if st[i] == State::Blocked {
                            let first = c.blocked_by(i).unwrap_or_default();
                            s.push(Span::styled(value.clone(), bg.fg(p.muted)));
                            s.push(Span::styled(format!("  needs {first} first"), bg.fg(p.yellow)));
                        } else if value.is_empty() {
                            if !placeholder.is_empty() {
                                s.push(Span::styled(placeholder.clone(), bg.fg(p.muted).add_modifier(Modifier::ITALIC)));
                            }
                            if c.needs(i) {
                                let gap = if placeholder.is_empty() { "" } else { "  " };
                                s.push(Span::styled(format!("{gap}needed"), bg.fg(p.yellow)));
                            }
                        } else {
                            // the end of a long value
                            let room = w.saturating_sub(col + 1);
                            let n = value.chars().count();
                            let shown: String = value.chars().skip(n.saturating_sub(room)).collect();
                            s.push(Span::styled(shown, bg.fg(p.bright)));
                        }
                        if on {
                            let n = value.chars().count().min(w.saturating_sub(col + 1));
                            cursor = Some((l.len(), Some(col + n)));
                        }
                        l.push(fill(Line::from(s).style(bg), w, on));
                    }
                }
            }
        }
        l.push(Line::from(""));
        l.push(self.head("runs", w));
        let line = c.line();
        for (n, part) in wrap(&line, w.saturating_sub(4)).into_iter().enumerate() {
            l.push(Line::from(vec![
                Span::styled(if n == 0 { " $ " } else { "   " }, Style::new().fg(p.muted)),
                Span::styled(part, Style::new().fg(p.fg)),
            ]));
        }
        if let Some(q) = c.asks() {
            l.push(Line::from(Span::styled(format!(" asks first: {q}"), Style::new().fg(p.yellow))));
        }
        (l, cursor)
    }

    fn draw_details(&self, f: &mut ratatui::Frame, area: Rect, (lines, cursor): (Vec<Line<'static>>, Option<(usize, Option<usize>)>)) {
        let title = self.selected().map_or(String::new(), |c| self.cmds[c].name.clone());
        let block = self.block(&title, self.focus == Focus::Options);
        let inner = block.inner(area);
        // keep the picked option on screen when it doesn't all fit
        let h = inner.height as usize;
        let skip = match cursor {
            Some((row, _)) if h > 0 && row >= h => row + 1 - h,
            _ => 0,
        };
        f.render_widget(Paragraph::new(lines).scroll((skip as u16, 0)).block(block), area);
        if let Some((row, Some(col))) = cursor
            && self.confirm.is_none()
            && h > 0
        {
            let y = inner.y + (row - skip) as u16;
            let x = (inner.x + col as u16).min(inner.right().saturating_sub(1));
            if y < inner.bottom() {
                f.set_cursor_position(Position::new(x, y));
            }
        }
    }

    fn draw_hints(&self, f: &mut ratatui::Frame, area: Rect) {
        let p = &self.pal;
        if let Some((msg, err)) = &self.message {
            let c = if *err { p.red } else { p.green };
            f.render_widget(Paragraph::new(Span::styled(format!(" {msg}"), Style::new().fg(c))), area);
            return;
        }
        let mut keys: Vec<(&str, &str)> = Vec::new();
        match self.focus {
            Focus::List => {
                keys.extend([("type", "filter"), ("↑↓", "move")]);
                if !self.shown_fields().is_empty() {
                    keys.push(("tab", "options"));
                }
                if self.selected().is_some() {
                    keys.push(("enter", "run"));
                }
                keys.push(("esc", if self.filter.is_empty() { "quit" } else { "clear" }));
            }
            Focus::Options => {
                let field = self.selected().map(|c| &self.cmds[c].fields[self.opt]);
                keys.push(match field {
                    Some(Field::Flag { .. }) => ("space", "toggle"),
                    Some(Field::Choice { .. }) => ("←→", "choose"),
                    _ => ("type", "fill in"),
                });
                keys.extend([("↑↓", "move"), ("enter", "run"), ("esc", "back")]);
            }
        }
        let mut spans = vec![Span::raw(" ")];
        for (i, (k, what)) in keys.iter().enumerate() {
            if i > 0 {
                spans.push(Span::styled(" · ", Style::new().fg(p.surface)));
            }
            spans.push(Span::styled(*k, Style::new().fg(p.accent)));
            spans.push(Span::styled(format!(" {what}"), Style::new().fg(p.muted)));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), area);
    }

    fn draw_confirm(&self, f: &mut ratatui::Frame, q: &str) {
        let p = &self.pal;
        let Some(c) = self.selected() else { return };
        let line = self.cmds[c].line();
        let a = f.area();
        let w = (q.chars().count().max(line.chars().count() + 2).max(30) as u16 + 6).min(a.width.saturating_sub(2));
        let lines = vec![
            Line::from(""),
            Line::from(Span::styled(format!("  {q}"), Style::new().fg(p.bright).add_modifier(Modifier::BOLD))),
            Line::from(vec![Span::styled("  $ ", Style::new().fg(p.muted)), Span::styled(line, Style::new().fg(p.fg))]),
            Line::from(""),
            Line::from(vec![
                Span::styled("  y", Style::new().fg(p.accent)),
                Span::styled(" run it", Style::new().fg(p.muted)),
                Span::styled(" · ", Style::new().fg(p.surface)),
                Span::styled("any key", Style::new().fg(p.accent)),
                Span::styled(" no", Style::new().fg(p.muted)),
            ]),
        ];
        let h = (lines.len() as u16 + 2).min(a.height);
        let area = Rect::new(a.x + a.width.saturating_sub(w) / 2, a.y + a.height.saturating_sub(h) / 2, w, h);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(p.accent))
            .title_top(Line::from(Span::styled(
                format!(" {} ", self.cmds[c].name),
                Style::new().fg(p.accent).add_modifier(Modifier::BOLD),
            )));
        f.render_widget(Clear, area);
        f.render_widget(Paragraph::new(lines).block(block), area);
    }
}

/// the picked row's background across all `w` columns
fn fill(mut line: Line<'static>, w: usize, on: bool) -> Line<'static> {
    let rest = w.saturating_sub(line.width());
    if on && rest > 0 {
        line.spans.push(Span::styled(" ".repeat(rest), line.style));
    }
    line
}

/// `s` cut to `w` columns, with … where it's cut
fn fit(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        s.to_string()
    } else if w == 0 {
        String::new()
    } else {
        let mut t: String = s.chars().take(w - 1).collect();
        t.push('…');
        t
    }
}

/// `s` in lines of at most `w` columns, broken between words
fn wrap(s: &str, w: usize) -> Vec<String> {
    let w = w.max(10);
    let mut out: Vec<String> = Vec::new();
    for word in s.split_whitespace() {
        match out.last_mut() {
            Some(l) if l.chars().count() + 1 + word.chars().count() <= w => {
                l.push(' ');
                l.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::tests::sample;
    use ratatui::backend::TestBackend;

    fn screen(app: &mut App, w: u16, h: u16) -> String {
        let mut t = ratatui::Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| app.draw(f)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn key(app: &mut App, c: KeyCode) {
        app.key(KeyEvent::new(c, KeyModifiers::NONE));
    }

    fn typed(app: &mut App, s: &str) {
        for c in s.chars() {
            key(app, KeyCode::Char(c));
        }
    }

    fn app() -> App {
        App::new(sample(), vec!["push".into(), "gone".into()], Palette::default())
    }

    fn name(app: &App) -> &str {
        &app.cmds[app.selected().unwrap()].name
    }

    #[test]
    fn recent_first_then_groups() {
        let mut a = app();
        assert_eq!(name(&a), "push");
        let s = screen(&mut a, 120, 30);
        assert!(s.contains(" recent ─"), "{s}");
        assert!(s.contains(" daily ─"), "{s}");
        assert!(s.contains(" › push"), "{s}");
        assert!(s.contains("$ nx push"), "{s}");
        assert!(!s.contains("gone"), "{s}");
        key(&mut a, KeyCode::Down);
        assert_eq!(name(&a), "rebuild");
        key(&mut a, KeyCode::Up);
        key(&mut a, KeyCode::Up);
        assert_eq!(name(&a), "push");
    }

    #[test]
    fn filter_ranks_names_first() {
        let mut a = app();
        typed(&mut a, "re");
        assert_eq!(name(&a), "rebuild");
        key(&mut a, KeyCode::Esc);
        // the description only by whole words: not "cache" for "host"
        typed(&mut a, "host");
        let names: Vec<&str> = a.rows.iter().filter_map(|r| match r { Row::Cmd(i, _) => Some(a.cmds[*i].name.as_str()), _ => None }).collect();
        assert_eq!(names, ["host", "push"]);
        key(&mut a, KeyCode::Esc);
        typed(&mut a, "re");
        typed(&mut a, "zzz");
        assert_eq!(a.selected(), None);
        let s = screen(&mut a, 120, 30);
        assert!(s.contains("nothing matches"), "{s}");
        key(&mut a, KeyCode::Enter);
        assert!(!a.done);
        key(&mut a, KeyCode::Esc);
        assert_eq!(name(&a), "push");
        key(&mut a, KeyCode::Esc);
        assert!(a.done && a.chosen.is_none());
    }

    #[test]
    fn options_fill_in_and_run() {
        let mut a = app();
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Char(' '));
        key(&mut a, KeyCode::Down);
        typed(&mut a, "fix bar");
        let s = screen(&mut a, 120, 30);
        assert!(s.contains("[x] skip checking"), "{s}");
        assert!(s.contains("$ nx push --no-check 'fix bar'"), "{s}");
        key(&mut a, KeyCode::Enter);
        assert!(a.done);
        assert_eq!(a.cmds[a.chosen.unwrap()].args(), ["--no-check", "fix bar"]);
    }

    #[test]
    fn asks_for_whats_needed_and_confirms() {
        let mut a = app();
        typed(&mut a, "host");
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Right);
        let s = screen(&mut a, 120, 30);
        assert!(s.contains("name  needed"), "{s}");
        key(&mut a, KeyCode::Enter);
        assert!(!a.done);
        assert_eq!(a.opt, 1);
        assert!(screen(&mut a, 120, 30).contains("host needs a name"));
        typed(&mut a, "x1");
        key(&mut a, KeyCode::Enter);
        assert!(a.confirm.is_some());
        let s = screen(&mut a, 120, 30);
        assert!(s.contains("make this machine its own host?"), "{s}");
        key(&mut a, KeyCode::Char('n'));
        assert!(!a.done && a.confirm.is_none());
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Char('y'));
        assert!(a.done);
        assert_eq!(a.cmds[a.chosen.unwrap()].line(), "nx host x1");
    }

    #[test]
    fn hidden_fields_are_skipped() {
        let mut a = app();
        typed(&mut a, "host");
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Left);
        // import: only its file shows
        assert_eq!(a.shown_fields(), [0, 2]);
        key(&mut a, KeyCode::Down);
        assert_eq!(a.opt, 2);
        let s = screen(&mut a, 120, 30);
        assert!(s.contains("file"), "{s}");
        assert!(!s.contains("name "), "{s}");
    }

    #[test]
    fn a_skipped_value_stops_the_run() {
        let mut a = app();
        typed(&mut a, "autostart");
        key(&mut a, KeyCode::Tab);
        key(&mut a, KeyCode::Right);
        key(&mut a, KeyCode::Down);
        key(&mut a, KeyCode::Down);
        typed(&mut a, "10");
        let s = screen(&mut a, 120, 30);
        assert!(s.contains("seconds  10  needs app first"), "{s}");
        key(&mut a, KeyCode::Enter);
        assert!(!a.done);
        assert_eq!(a.opt, 1);
        typed(&mut a, "kitty");
        key(&mut a, KeyCode::Enter);
        assert!(a.done);
        assert_eq!(a.cmds[a.chosen.unwrap()].line(), "nx autostart add kitty 10");
    }

    #[test]
    fn no_options_says_so() {
        let mut a = app();
        typed(&mut a, "clean");
        key(&mut a, KeyCode::Tab);
        assert_eq!(a.focus, Focus::List);
        assert!(screen(&mut a, 120, 30).contains("clean has no options"));
        key(&mut a, KeyCode::Enter);
        assert!(a.confirm.is_some());
        key(&mut a, KeyCode::Enter);
        assert!(!a.done && a.confirm.is_none());
        key(&mut a, KeyCode::Enter);
        key(&mut a, KeyCode::Char('Y'));
        assert!(a.done && a.chosen.is_some());
    }

    #[test]
    fn narrow_stacks_the_panes() {
        let mut a = app();
        let s = screen(&mut a, 60, 30);
        let list = s.lines().position(|l| l.starts_with("╭ nx ")).unwrap();
        let detail = s.lines().position(|l| l.starts_with("╭ push ")).unwrap();
        assert!(detail > list + 5, "{s}");
        // and small ones don't panic
        for (w, h) in [(10, 3), (20, 6), (40, 8), (89, 12), (200, 60)] {
            screen(&mut a, w, h);
        }
    }

    #[test]
    fn long_lists_scroll_to_the_pick() {
        let mut a = app();
        for _ in 0..20 {
            key(&mut a, KeyCode::Down);
        }
        assert_eq!(name(&a), "run");
        let s = screen(&mut a, 120, 10);
        assert!(s.contains(" › run"), "{s}");
    }

    #[test]
    fn random_keys_never_panic() {
        let keys = [
            KeyCode::Up, KeyCode::Down, KeyCode::Left, KeyCode::Right, KeyCode::Tab, KeyCode::BackTab,
            KeyCode::Backspace, KeyCode::Esc, KeyCode::PageUp, KeyCode::PageDown, KeyCode::Enter,
            KeyCode::Char(' '), KeyCode::Char('h'), KeyCode::Char('o'), KeyCode::Char('é'), KeyCode::Char('~'),
            KeyCode::Char('/'), KeyCode::Char('1'),
        ];
        let mut seed: u64 = 7;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for round in 0..300 {
            let mut a = app();
            for _ in 0..60 {
                let code = keys[next(keys.len())];
                let m = if next(10) == 0 { KeyModifiers::CONTROL } else { KeyModifiers::NONE };
                if m == KeyModifiers::CONTROL && code == KeyCode::Char('c') {
                    continue;
                }
                a.key(KeyEvent::new(code, m));
                if a.done {
                    break;
                }
                let (w, h) = [(120, 30), (60, 20), (30, 8), (90, 12), (200, 6), (12, 4)][round % 6];
                screen(&mut a, w, h);
                // the pick is always a command when there is one
                assert!(a.rows.is_empty() || matches!(a.rows[a.sel], Row::Cmd(..)));
                if let Some(c) = a.chosen {
                    assert!(a.cmds[c].missing().is_none());
                }
            }
        }
    }

    #[test]
    fn wraps_and_fits() {
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!(fit("abc", 4), "abc");
        assert_eq!(wrap("one two three four", 10), ["one two", "three four"]);
        assert!(wrap("", 10).is_empty());
    }
}
