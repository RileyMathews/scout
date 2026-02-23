use crate::model::{ForeignKeyEdge, SchemaGraph, TableRef};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Terminal;
use std::io::{self, Stdout};

pub fn run(graph: &SchemaGraph) -> Result<()> {
    let mut terminal = setup_terminal()?;
    let app = App::new(graph);
    let result = run_loop(&mut terminal, graph, app);
    restore_terminal(&mut terminal)?;
    result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    graph: &SchemaGraph,
    mut app: App,
) -> Result<()> {
    loop {
        terminal.draw(|frame| draw(frame, graph, &app))?;

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }

            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                break;
            }

            match app.mode {
                Mode::TablePicker => handle_picker_key(&mut app, graph, key),
                Mode::Explorer => handle_explorer_key(&mut app, graph, key),
                Mode::JoinPathResult => handle_join_path_result_key(&mut app, key),
            }
        }
    }

    Ok(())
}

fn draw(frame: &mut ratatui::Frame, graph: &SchemaGraph, app: &App) {
    match app.mode {
        Mode::TablePicker => draw_picker(frame, graph, app),
        Mode::Explorer => draw_explorer(frame, graph, app),
        Mode::JoinPathResult => draw_join_path_result(frame, app),
    }
}

fn draw_picker(frame: &mut ratatui::Frame, graph: &SchemaGraph, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(frame.area());

    let title_text = match app.join_pick_stage {
        Some(JoinPickStage::From) => {
            format!(
                "Scout - select join source table (schema: {})",
                app.schema_label(graph)
            )
        }
        Some(JoinPickStage::To) => {
            let from = app
                .join_from
                .as_ref()
                .map(|t| t.display_name())
                .unwrap_or_else(|| "(none)".to_string());
            format!(
                "Scout - select join destination table (from: {from}) (schema: {})",
                app.schema_label(graph)
            )
        }
        None => format!("Scout - table picker (schema: {})", app.schema_label(graph)),
    };

    let title =
        Paragraph::new(title_text).block(Block::default().borders(Borders::ALL).title("Home"));
    frame.render_widget(title, chunks[0]);

    let search = Paragraph::new(app.query.as_str())
        .block(Block::default().borders(Borders::ALL).title("Search"));
    frame.render_widget(search, chunks[1]);

    let filtered = app.filtered_table_indices(graph);
    let items: Vec<ListItem> = if filtered.is_empty() {
        vec![ListItem::new("(no matching tables)")]
    } else {
        filtered
            .iter()
            .map(|idx| {
                let table = &graph.tables[*idx];
                ListItem::new(table.id.display_name())
            })
            .collect()
    };

    let mut state = ListState::default();
    if !filtered.is_empty() {
        state.select(Some(
            app.picker_selected.min(filtered.len().saturating_sub(1)),
        ));
    }

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title("Tables"))
        .highlight_style(
            Style::default()
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, chunks[2], &mut state);

    let footer = Paragraph::new(
        "Type to search | Alt+J/K move | Enter/Ctrl+O open | Alt+P join path | Esc cancel join | Ctrl+C quit",
    )
    .style(Style::default().fg(Color::DarkGray));
    frame.render_widget(footer, chunks[3]);
}

fn draw_explorer(frame: &mut ratatui::Frame, graph: &SchemaGraph, app: &App) {
    let Some(current_table) = app.current_table.as_ref() else {
        return;
    };

    let Some(view) = graph.table_view(&current_table.schema, &current_table.name) else {
        let msg = Paragraph::new("Current table not found in graph")
            .block(Block::default().borders(Borders::ALL).title("Error"));
        frame.render_widget(msg, frame.area());
        return;
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .split(frame.area());

    let title = Paragraph::new(format!("Explorer - {}", view.table.id.display_name()))
        .block(Block::default().borders(Borders::ALL).title("Table"));
    frame.render_widget(title, rows[0]);

    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(68), Constraint::Percentage(32)])
        .split(rows[1]);

    let fk_targets = graph.fk_column_targets(&view.table.id.schema, &view.table.id.name);

    let column_items: Vec<ListItem> = view
        .table
        .columns
        .iter()
        .map(|col| {
            let mut spans = vec![Span::raw(format!("{}: {}", col.name, col.data_type))];
            if let Some(targets) = fk_targets.get(&col.name) {
                if let Some(target) = targets.first() {
                    spans.push(Span::styled(
                        format!("  -> {}", target.display_name()),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ));
                }
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let mut column_state = ListState::default();
    if !view.table.columns.is_empty() {
        column_state.select(Some(
            app.column_selected
                .min(view.table.columns.len().saturating_sub(1)),
        ));
    }

    let column_title = if app.focus == FocusPane::Columns {
        "Columns (focused)"
    } else {
        "Columns"
    };

    let columns_list = List::new(column_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(column_title)
                .border_style(if app.focus == FocusPane::Columns {
                    Style::default().fg(Color::Cyan)
                } else {
                    Style::default()
                }),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");
    frame.render_stateful_widget(columns_list, panes[0], &mut column_state);

    let inbound_items: Vec<ListItem> = if view.inbound_fks.is_empty() {
        vec![ListItem::new("(none)")]
    } else {
        view.inbound_fks
            .iter()
            .map(|fk| {
                ListItem::new(format!(
                    "{} ({})",
                    fk.from_table.display_name(),
                    fk.from_columns.join(", ")
                ))
            })
            .collect()
    };

    let mut inbound_state = ListState::default();
    if !view.inbound_fks.is_empty() {
        inbound_state.select(Some(
            app.inbound_selected
                .min(view.inbound_fks.len().saturating_sub(1)),
        ));
    }

    let inbound_title = if app.focus == FocusPane::Inbound {
        "Referenced By (focused)"
    } else {
        "Referenced By"
    };

    let inbound_list = List::new(inbound_items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(inbound_title)
                .border_style(if app.focus == FocusPane::Inbound {
                    Style::default().fg(Color::Cyan)
                } else {
                    Style::default()
                }),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");
    frame.render_stateful_widget(inbound_list, panes[1], &mut inbound_state);

    let footer = Paragraph::new(
        "Tab switch pane | j/k move | Enter jump | Backspace back | Esc picker | Ctrl+C quit",
    )
    .style(Style::default().fg(Color::DarkGray));
    frame.render_widget(footer, rows[2]);
}

fn draw_join_path_result(frame: &mut ratatui::Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(6),
            Constraint::Length(1),
        ])
        .split(frame.area());

    let title_text = match (&app.join_from, &app.join_to) {
        (Some(from), Some(to)) => {
            format!(
                "Join path: {} -> {}",
                from.display_name(),
                to.display_name()
            )
        }
        _ => "Join path".to_string(),
    };
    let title = Paragraph::new(title_text).block(Block::default().borders(Borders::ALL));
    frame.render_widget(title, chunks[0]);

    if let Some(paths) = &app.join_paths {
        if paths.is_empty() {
            let body = Paragraph::new("No join paths found using foreign keys.")
                .block(Block::default().borders(Borders::ALL).title("Result"));
            frame.render_widget(body, chunks[1]);
        } else {
            let max_visible = 6usize;
            let visible_count = paths.len().min(max_visible);
            let option_constraints: Vec<Constraint> = (0..visible_count)
                .map(|_| Constraint::Ratio(1, visible_count as u32))
                .collect();
            let option_chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints(option_constraints)
                .split(chunks[1]);

            for (idx, area) in option_chunks.iter().enumerate() {
                let rendered = paths[idx]
                    .iter()
                    .map(|table| table.display_name())
                    .collect::<Vec<_>>()
                    .join(" -> ");

                let option_title = if idx + 1 == paths.len() || idx + 1 < visible_count {
                    format!("Option {}", idx + 1)
                } else {
                    format!(
                        "Option {} (showing first {} of {})",
                        idx + 1,
                        visible_count,
                        paths.len()
                    )
                };

                let option = Paragraph::new(rendered)
                    .wrap(Wrap { trim: false })
                    .block(Block::default().borders(Borders::ALL).title(option_title));
                frame.render_widget(option, *area);
            }
        }
    } else {
        let body = Paragraph::new("No join paths found using foreign keys.")
            .block(Block::default().borders(Borders::ALL).title("Result"));
        frame.render_widget(body, chunks[1]);
    }

    let footer = Paragraph::new(
        "Enter new join path | Backspace pick destination again | Esc table picker | Ctrl+C quit",
    )
    .style(Style::default().fg(Color::DarkGray));
    frame.render_widget(footer, chunks[2]);
}

fn handle_picker_key(app: &mut App, graph: &SchemaGraph, key: KeyEvent) {
    if let Some(action) = picker_control_action(key) {
        match action {
            PickerAction::MoveDown => app.move_picker_selection(graph, 1),
            PickerAction::MoveUp => app.move_picker_selection(graph, -1),
            PickerAction::Open => select_picker_item(app, graph),
            PickerAction::StartJoinPath => app.start_join_pick(),
        }
        return;
    }

    match key.code {
        KeyCode::Esc => app.cancel_join_pick(),
        KeyCode::Backspace => {
            app.query.pop();
            app.picker_selected = 0;
        }
        KeyCode::Up => app.move_picker_selection(graph, -1),
        KeyCode::Down => app.move_picker_selection(graph, 1),
        KeyCode::Char(c) => {
            if !c.is_control() {
                app.query.push(c);
                app.picker_selected = 0;
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PickerAction {
    MoveDown,
    MoveUp,
    Open,
    StartJoinPath,
}

fn picker_control_action(key: KeyEvent) -> Option<PickerAction> {
    match key.code {
        KeyCode::Enter => Some(PickerAction::Open),
        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::ALT) => {
            Some(PickerAction::MoveDown)
        }
        KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::ALT) => {
            Some(PickerAction::MoveUp)
        }
        KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::ALT) => Some(PickerAction::Open),
        KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            Some(PickerAction::Open)
        }
        KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::ALT) => {
            Some(PickerAction::StartJoinPath)
        }
        _ => None,
    }
}

fn select_picker_item(app: &mut App, graph: &SchemaGraph) {
    if app.join_pick_stage.is_some() {
        select_join_path_table(app, graph);
    } else {
        open_selected_table(app, graph);
    }
}

fn open_selected_table(app: &mut App, graph: &SchemaGraph) {
    let filtered = app.filtered_table_indices(graph);
    if filtered.is_empty() {
        return;
    }
    let idx = filtered[app.picker_selected.min(filtered.len().saturating_sub(1))];
    let table = graph.tables[idx].id.clone();
    app.current_table = Some(table);
    app.mode = Mode::Explorer;
    app.focus = FocusPane::Columns;
    app.column_selected = 0;
    app.inbound_selected = 0;
    app.history.clear();
    app.cancel_join_pick();
}

fn select_join_path_table(app: &mut App, graph: &SchemaGraph) {
    let filtered = app.filtered_table_indices(graph);
    if filtered.is_empty() {
        return;
    }

    let idx = filtered[app.picker_selected.min(filtered.len().saturating_sub(1))];
    let table = graph.tables[idx].id.clone();

    match app.join_pick_stage {
        Some(JoinPickStage::From) => {
            app.join_from = Some(table);
            app.join_to = None;
            app.join_paths = None;
            app.join_pick_stage = Some(JoinPickStage::To);
            app.query.clear();
            app.picker_selected = 0;
        }
        Some(JoinPickStage::To) => {
            app.join_to = Some(table);
            app.compute_join_path(graph);
            app.mode = Mode::JoinPathResult;
        }
        None => {}
    }
}

fn handle_explorer_key(app: &mut App, graph: &SchemaGraph, key: KeyEvent) {
    let Some(current_table) = app.current_table.as_ref().cloned() else {
        app.mode = Mode::TablePicker;
        return;
    };
    let Some(view) = graph.table_view(&current_table.schema, &current_table.name) else {
        app.mode = Mode::TablePicker;
        return;
    };

    match key.code {
        KeyCode::Esc => app.mode = Mode::TablePicker,
        KeyCode::BackTab | KeyCode::Tab => {
            app.focus = match app.focus {
                FocusPane::Columns => FocusPane::Inbound,
                FocusPane::Inbound => FocusPane::Columns,
            }
        }
        KeyCode::Char('k') | KeyCode::Up => match app.focus {
            FocusPane::Columns => {
                app.column_selected = app.column_selected.saturating_sub(1);
            }
            FocusPane::Inbound => {
                app.inbound_selected = app.inbound_selected.saturating_sub(1);
            }
        },
        KeyCode::Char('j') | KeyCode::Down => match app.focus {
            FocusPane::Columns => {
                if !view.table.columns.is_empty() {
                    app.column_selected =
                        (app.column_selected + 1).min(view.table.columns.len() - 1);
                }
            }
            FocusPane::Inbound => {
                if !view.inbound_fks.is_empty() {
                    app.inbound_selected =
                        (app.inbound_selected + 1).min(view.inbound_fks.len() - 1);
                }
            }
        },
        KeyCode::Backspace => {
            if let Some(previous) = app.history.pop() {
                app.current_table = Some(previous);
                app.column_selected = 0;
                app.inbound_selected = 0;
                app.focus = FocusPane::Columns;
            }
        }
        KeyCode::Enter => match app.focus {
            FocusPane::Columns => {
                let Some(col) = view.table.columns.get(app.column_selected) else {
                    return;
                };
                if let Some(target) = first_fk_target_for_column(&view.outbound_fks, &col.name) {
                    app.jump_to(target, &current_table);
                }
            }
            FocusPane::Inbound => {
                if let Some(fk) = view.inbound_fks.get(app.inbound_selected) {
                    app.jump_to(fk.from_table.clone(), &current_table);
                }
            }
        },
        _ => {}
    }
}

fn handle_join_path_result_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.mode = Mode::TablePicker;
            app.cancel_join_pick();
        }
        KeyCode::Backspace => {
            app.mode = Mode::TablePicker;
            app.join_pick_stage = Some(JoinPickStage::To);
            app.join_paths = None;
            app.query.clear();
            app.picker_selected = 0;
        }
        KeyCode::Enter => {
            app.mode = Mode::TablePicker;
            app.start_join_pick();
        }
        _ => {}
    }
}

fn first_fk_target_for_column(edges: &[ForeignKeyEdge], column_name: &str) -> Option<TableRef> {
    for edge in edges {
        if edge.from_columns.iter().any(|name| name == column_name) {
            return Some(edge.to_table.clone());
        }
    }
    None
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let terminal = Terminal::new(backend)?;
    Ok(terminal)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    TablePicker,
    Explorer,
    JoinPathResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JoinPickStage {
    From,
    To,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusPane {
    Columns,
    Inbound,
}

#[derive(Debug)]
struct App {
    mode: Mode,
    query: String,
    picker_selected: usize,
    current_table: Option<TableRef>,
    focus: FocusPane,
    column_selected: usize,
    inbound_selected: usize,
    history: Vec<TableRef>,
    join_pick_stage: Option<JoinPickStage>,
    join_from: Option<TableRef>,
    join_to: Option<TableRef>,
    join_paths: Option<Vec<Vec<TableRef>>>,
}

impl App {
    fn new(_graph: &SchemaGraph) -> Self {
        Self {
            mode: Mode::TablePicker,
            query: String::new(),
            picker_selected: 0,
            current_table: None,
            focus: FocusPane::Columns,
            column_selected: 0,
            inbound_selected: 0,
            history: Vec::new(),
            join_pick_stage: None,
            join_from: None,
            join_to: None,
            join_paths: None,
        }
    }

    fn schema_label(&self, graph: &SchemaGraph) -> String {
        graph
            .tables
            .first()
            .map(|t| t.id.schema.clone())
            .unwrap_or_else(|| "(none)".to_string())
    }

    fn filtered_table_indices(&self, graph: &SchemaGraph) -> Vec<usize> {
        let query = self.query.trim();
        if query.is_empty() {
            return (0..graph.tables.len()).collect();
        }

        let query_lower = query.to_lowercase();
        let mut matches: Vec<(usize, i32, String)> = graph
            .tables
            .iter()
            .enumerate()
            .filter_map(|(idx, table)| {
                let target = table.id.name.to_lowercase();
                if let Some(score) = fuzzy_score(&query_lower, &target) {
                    Some((idx, score, target))
                } else {
                    None
                }
            })
            .collect();

        matches.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
        matches.into_iter().map(|(idx, _, _)| idx).collect()
    }

    fn move_picker_selection(&mut self, graph: &SchemaGraph, delta: i32) {
        let filtered = self.filtered_table_indices(graph);
        if filtered.is_empty() {
            self.picker_selected = 0;
            return;
        }

        let max = filtered.len() - 1;
        if delta < 0 {
            self.picker_selected = self.picker_selected.saturating_sub(1);
        } else if delta > 0 {
            self.picker_selected = (self.picker_selected + 1).min(max);
        }
    }

    fn jump_to(&mut self, target: TableRef, current: &TableRef) {
        if target == *current {
            return;
        }
        self.history.push(current.clone());
        self.current_table = Some(target);
        self.column_selected = 0;
        self.inbound_selected = 0;
        self.focus = FocusPane::Columns;
    }

    fn start_join_pick(&mut self) {
        self.mode = Mode::TablePicker;
        self.join_pick_stage = Some(JoinPickStage::From);
        self.join_from = None;
        self.join_to = None;
        self.join_paths = None;
        self.query.clear();
        self.picker_selected = 0;
    }

    fn cancel_join_pick(&mut self) {
        self.join_pick_stage = None;
        self.join_from = None;
        self.join_to = None;
        self.join_paths = None;
    }

    fn compute_join_path(&mut self, graph: &SchemaGraph) {
        self.join_paths = match (&self.join_from, &self.join_to) {
            (Some(from), Some(to)) => graph.join_paths(from, to),
            _ => None,
        };
    }
}

fn fuzzy_match(query: &str, candidate: &str) -> bool {
    let mut query_chars = query.chars();
    let mut next = query_chars.next();

    if next.is_none() {
        return true;
    }

    for c in candidate.chars() {
        if Some(c) == next {
            next = query_chars.next();
            if next.is_none() {
                return true;
            }
        }
    }

    false
}

fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }

    if query == candidate {
        return Some(10_000);
    }

    if candidate.starts_with(query) {
        return Some(7_500 - candidate.len() as i32);
    }

    if let Some(pos) = candidate.find(query) {
        return Some(6_000 - pos as i32);
    }

    if !fuzzy_match(query, candidate) {
        return None;
    }

    Some(1_000 - (candidate.len() as i32 - query.len() as i32).max(0))
}

#[cfg(test)]
mod tests {
    use super::{fuzzy_score, picker_control_action, PickerAction};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn fuzzy_score_prefers_exact_over_subsequence() {
        let exact = fuzzy_score("users", "users").unwrap();
        let subseq = fuzzy_score("users", "customers").unwrap();
        assert!(exact > subseq);
    }

    #[test]
    fn fuzzy_score_prefers_prefix_over_subsequence() {
        let prefix = fuzzy_score("user", "user_organizations").unwrap();
        let subseq = fuzzy_score("user", "customers").unwrap();
        assert!(prefix > subseq);
    }

    #[test]
    fn picker_control_action_opens_on_enter() {
        let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(picker_control_action(key), Some(PickerAction::Open));
    }

    #[test]
    fn picker_control_action_opens_on_ctrl_o() {
        let key = KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL);
        assert_eq!(picker_control_action(key), Some(PickerAction::Open));
    }
}
