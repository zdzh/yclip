use std::io::Write;

use anyhow::Result;
use crossterm::cursor;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use crossterm::execute;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

use crate::picker::{Candidate, Outcome, Picker};

/// Runs the **Picker** on `/dev/tty`, so the shell's command substitution can
/// still capture whatever we print on stdout.
pub fn run(candidates: Vec<Candidate>, all: bool) -> Result<Outcome> {
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    let mut backend_io = tty.try_clone()?;

    enable_raw_mode()?;
    execute!(backend_io, EnterAlternateScreen, cursor::Hide)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(backend_io))?;

    let mut picker = Picker::new(candidates, all);
    let result = event_loop(&mut terminal, &mut picker);

    disable_raw_mode().ok();
    execute!(terminal.backend_mut(), LeaveAlternateScreen, cursor::Show).ok();
    terminal.show_cursor().ok();
    let _ = std::io::stdout().flush();

    result
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<std::fs::File>>,
    picker: &mut Picker,
) -> Result<Outcome> {
    loop {
        terminal.draw(|f| draw(f, picker))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match (key.code, key.modifiers) {
            (KeyCode::Esc, _) | (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
                return Ok(Outcome::Cancel);
            }
            (KeyCode::Enter, _) => return Ok(picker.accept_run()),
            (KeyCode::Tab, _) => return Ok(picker.accept_insert()),
            (KeyCode::Char('a'), KeyModifiers::CONTROL) => picker.toggle_all(),
            (KeyCode::Up, _) | (KeyCode::Char('p'), KeyModifiers::CONTROL) => picker.up(),
            (KeyCode::Down, _) | (KeyCode::Char('n'), KeyModifiers::CONTROL) => picker.down(),
            (KeyCode::Backspace, _) => picker.backspace(),
            (KeyCode::Char(c), KeyModifiers::NONE)
            | (KeyCode::Char(c), KeyModifiers::SHIFT) => picker.insert_char(c),
            _ => {}
        }
    }
}

fn draw(f: &mut Frame, picker: &Picker) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(3)])
        .split(f.area());

    let visible = picker.visible();
    let items: Vec<ListItem> = visible
        .iter()
        .map(|c| {
            let mut spans = vec![Span::styled(
                c.alias.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            )];
            spans.push(Span::raw(format!("  {}", c.description)));
            if let Some(scope) = &c.scope_label {
                spans.push(Span::styled(
                    format!("  [{scope}]"),
                    Style::default().fg(Color::DarkGray),
                ));
            }
            let line = Line::from(spans);
            if c.in_scope {
                ListItem::new(line)
            } else {
                ListItem::new(line).style(Style::default().fg(Color::DarkGray))
            }
        })
        .collect();

    let title = if picker.all {
        "yclip — all commands".to_string()
    } else {
        "yclip — in scope (Ctrl-A for all)".to_string()
    };
    let list = List::new(items)
        .block(Block::bordered().title(title))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));

    let mut state = ListState::default();
    if !visible.is_empty() {
        state.select(Some(picker.selected));
    }
    f.render_stateful_widget(list, chunks[0], &mut state);

    let hint = if visible.is_empty() {
        "no match".to_string()
    } else {
        format!("{} of {} match(es)", visible.len(), picker.total())
    };
    let input = Paragraph::new(vec![
        Line::from(vec![Span::raw("> "), Span::raw(picker.query.clone())]),
        Line::from(Span::styled(
            format!("{hint}   ⏎ run · Tab insert · Esc cancel"),
            Style::default().fg(Color::DarkGray),
        )),
    ])
    .block(Block::bordered().title("filter"));
    f.render_widget(input, chunks[1]);
}
