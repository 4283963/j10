use crate::topology::{SpanNode, TraceTree};
use crate::diagnosis::{DiagnosisReport, analyze_traces};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph, Scrollbar, ScrollbarOrientation, Wrap};
use std::io;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};

pub struct App<'a> {
    pub trees: Vec<TraceTree>,
    pub selected_trace: usize,
    pub scroll_offset: usize,
    pub focus_service: &'a str,
    pub flat_nodes: Vec<FlatNode>,
    pub show_diagnosis: bool,
    pub diagnosis_report: Option<DiagnosisReport>,
    pub diagnosis_scroll: usize,
}

#[derive(Clone)]
pub struct FlatNode {
    pub trace_id: String,
    pub span_id: String,
    pub service_name: String,
    pub operation: String,
    pub duration: u64,
    pub duration_percent: f64,
    pub depth: usize,
    pub is_slow: bool,
    pub is_last: Vec<bool>,
}

impl<'a> App<'a> {
    pub fn new(trees: Vec<TraceTree>, focus_service: &'a str, show_diagnosis: bool) -> Self {
        let mut flat_nodes = Vec::new();
        for tree in &trees {
            if let Some(root) = &tree.root {
                flatten_tree(root, &tree.trace_id, &mut flat_nodes, Vec::new());
            }
        }
        let diagnosis_report = if show_diagnosis {
            Some(analyze_traces(&trees))
        } else {
            None
        };
        App {
            trees,
            selected_trace: 0,
            scroll_offset: 0,
            focus_service,
            flat_nodes,
            show_diagnosis,
            diagnosis_report,
            diagnosis_scroll: 0,
        }
    }

    pub fn next_trace(&mut self) {
        if self.selected_trace + 1 < self.trees.len() {
            self.selected_trace += 1;
        }
    }

    pub fn prev_trace(&mut self) {
        if self.selected_trace > 0 {
            self.selected_trace -= 1;
        }
    }

    pub fn scroll_down(&mut self) {
        self.scroll_offset = self.scroll_offset.saturating_add(1);
    }

    pub fn scroll_up(&mut self) {
        self.scroll_offset = self.scroll_offset.saturating_sub(1);
    }

    pub fn diagnosis_scroll_down(&mut self) {
        self.diagnosis_scroll = self.diagnosis_scroll.saturating_add(1);
    }

    pub fn diagnosis_scroll_up(&mut self) {
        self.diagnosis_scroll = self.diagnosis_scroll.saturating_sub(1);
    }
}

fn flatten_tree(
    node: &SpanNode,
    trace_id: &str,
    result: &mut Vec<FlatNode>,
    prefix: Vec<bool>,
) {
    let flat_node = FlatNode {
        trace_id: trace_id.to_string(),
        span_id: node.span.span_id.clone(),
        service_name: node.span.service_name.clone(),
        operation: node.span.operation.clone(),
        duration: node.span.duration,
        duration_percent: node.duration_percent,
        depth: node.depth,
        is_slow: node.is_slow,
        is_last: prefix.clone(),
    };
    result.push(flat_node);

    let count = node.children.len();
    for (i, child) in node.children.iter().enumerate() {
        let mut new_prefix = prefix.clone();
        new_prefix.push(i == count - 1);
        flatten_tree(child, trace_id, result, new_prefix);
    }
}

pub fn run_app(trees: Vec<TraceTree>, focus_service: &str, show_diagnosis: bool) -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let app = App::new(trees, focus_service, show_diagnosis);
    let res = run_event_loop(&mut terminal, app);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        eprintln!("{:?}", err)
    }
    Ok(())
}

fn run_event_loop<B: Backend>(terminal: &mut Terminal<B>, mut app: App) -> io::Result<()> {
    loop {
        terminal.draw(|f| ui(f, &app))?;

        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') => return Ok(()),
                    KeyCode::Char('j') | KeyCode::Down => {
                        if app.show_diagnosis {
                            app.diagnosis_scroll_down();
                        } else {
                            app.scroll_down();
                        }
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        if app.show_diagnosis {
                            app.diagnosis_scroll_up();
                        } else {
                            app.scroll_up();
                        }
                    }
                    KeyCode::Char('n') => app.next_trace(),
                    KeyCode::Char('p') => app.prev_trace(),
                    KeyCode::Tab => {
                        app.show_diagnosis = !app.show_diagnosis;
                    }
                    _ => {}
                }
            }
        }
    }
}

fn ui(f: &mut Frame, app: &App) {
    let size = f.size();
    
    if app.show_diagnosis && app.diagnosis_report.is_some() {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .margin(1)
            .constraints(
                [
                    Constraint::Length(3),
                    Constraint::Percentage(50),
                    Constraint::Percentage(50),
                    Constraint::Length(3),
                ]
                .as_ref(),
            )
            .split(size);

        let header = Paragraph::new(
            vec![
                Line::from(vec![
                    Span::styled(
                        format!(
                            " Trace Analyzer - Focus: {} | Traces: {} | Selected: {}/{} | DIAGNOSIS MODE ",
                            app.focus_service,
                            app.trees.len(),
                            app.selected_trace + 1,
                            app.trees.len()
                        ),
                        Style::default().add_modifier(Modifier::BOLD).fg(Color::Magenta),
                    ),
                ]),
            ]
        )
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Blue)));
        f.render_widget(header, chunks[0]);

        let tree_content = build_tree_content(app);
        let paragraph = Paragraph::new(tree_content)
            .block(Block::default().borders(Borders::ALL).title(" Call Tree "))
            .scroll((app.scroll_offset as u16, 0))
            .wrap(Wrap { trim: false });
        f.render_widget(paragraph, chunks[1]);

        let diagnosis_content = build_diagnosis_content(app.diagnosis_report.as_ref().unwrap());
        let diagnosis_paragraph = Paragraph::new(diagnosis_content)
            .block(Block::default().borders(Borders::ALL).title(" 📋 Bottleneck Diagnosis Report "))
            .scroll((app.diagnosis_scroll as u16, 0))
            .wrap(Wrap { trim: false });
        f.render_widget(diagnosis_paragraph, chunks[2]);

        let footer = Paragraph::new(vec![Line::from(vec![
            Span::styled(" ↑/k: Up ", Style::default().fg(Color::Gray)),
            Span::styled(" ↓/j: Down ", Style::default().fg(Color::Gray)),
            Span::styled(" n: Next Trace ", Style::default().fg(Color::Gray)),
            Span::styled(" p: Prev Trace ", Style::default().fg(Color::Gray)),
            Span::styled(" Tab: Toggle Diagnosis ", Style::default().fg(Color::Magenta)),
            Span::styled(" q: Quit ", Style::default().fg(Color::Gray)),
        ])])
        .block(Block::default().borders(Borders::ALL));
        f.render_widget(footer, chunks[3]);
    } else {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .margin(1)
            .constraints(
                [
                    Constraint::Length(3),
                    Constraint::Min(0),
                    Constraint::Length(3),
                ]
                .as_ref(),
            )
            .split(size);

        let header = Paragraph::new(
            vec![
                Line::from(vec![
                    Span::styled(
                        format!(
                            " Trace Analyzer - Focus: {} | Traces: {} | Selected: {}/{} ",
                            app.focus_service,
                            app.trees.len(),
                            app.selected_trace + 1,
                            app.trees.len()
                        ),
                        Style::default().add_modifier(Modifier::BOLD).fg(Color::Cyan),
                    ),
                ]),
            ]
        )
        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::Blue)));
        f.render_widget(header, chunks[0]);

        let tree_content = build_tree_content(app);
        let paragraph = Paragraph::new(tree_content)
            .block(Block::default().borders(Borders::ALL).title(" Call Tree "))
            .scroll((app.scroll_offset as u16, 0))
            .wrap(Wrap { trim: false });
        f.render_widget(paragraph, chunks[1]);

        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(Some("↑"))
            .end_symbol(Some("↓"));
        f.render_stateful_widget(
            scrollbar,
            chunks[1].inner(Margin::new(0, 1)),
            &mut ScrollbarState::new(app.flat_nodes.len().saturating_sub(1))
                .position(app.scroll_offset),
        );

        let footer = Paragraph::new(vec![Line::from(vec![
            Span::styled(" ↑/k: Up ", Style::default().fg(Color::Gray)),
            Span::styled(" ↓/j: Down ", Style::default().fg(Color::Gray)),
            Span::styled(" n: Next Trace ", Style::default().fg(Color::Gray)),
            Span::styled(" p: Prev Trace ", Style::default().fg(Color::Gray)),
            Span::styled(" q: Quit ", Style::default().fg(Color::Gray)),
        ])])
        .block(Block::default().borders(Borders::ALL));
        f.render_widget(footer, chunks[2]);
    }
}

fn build_diagnosis_content(report: &DiagnosisReport) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();

    lines.push(Line::from(vec![
        Span::styled("📊 总体统计: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
    ]));
    lines.push(Line::from(vec![
        Span::raw(format!("  总链路数: {}  |  ", report.total_traces)),
        Span::raw(format!("总 Span 数: {}  |  ", report.total_spans)),
        Span::styled(format!("慢链路数: {} ({:.1}%)", 
            report.slow_traces,
            if report.total_traces > 0 {
                report.slow_traces as f64 / report.total_traces as f64 * 100.0
            } else { 0.0 }
        ), if report.slow_traces > 0 { Style::default().fg(Color::Red) } else { Style::default().fg(Color::Green) }),
    ]));
    lines.push(Line::from(vec![
        Span::raw(format!("  平均链路耗时: {:.1}ms  |  ", report.avg_trace_duration / 1000.0)),
        Span::raw(format!("P95 链路耗时: {}ms", report.p95_trace_duration / 1000)),
    ]));
    lines.push(Line::from(vec![Span::raw("")]));

    lines.push(Line::from(vec![
        Span::styled("🌐 服务间调用延迟分析 (Top 5): ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
    ]));
    lines.push(Line::from(vec![
        Span::styled(format!("{:<20} {:<20} {:>10} {:>8} {:>10} {:>10}", 
            "FROM", "TO", "AVG(ms)", "COUNT", "MAX(ms)", "VAR"),
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        ),
    ]));
    lines.push(Line::from(vec![Span::raw("─".repeat(80))]));

    for edge in report.edge_latencies.iter().take(5) {
        let avg_ms = edge.avg_latency / 1000.0;
        let max_ms = edge.max_latency / 1000;
        let var = edge.variance / 1_000_000.0;
        
        let is_slow = avg_ms > 100.0;
        let style = if is_slow {
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        
        lines.push(Line::from(vec![
            Span::styled(
                format!("{:<20} {:<20} {:>10.1} {:>8} {:>10} {:>10.1}", 
                    edge.from_service,
                    edge.to_service,
                    avg_ms,
                    edge.call_count,
                    max_ms,
                    var
                ),
                style
            ),
        ]));
    }

    lines.push(Line::from(vec![Span::raw("")]));
    lines.push(Line::from(vec![
        Span::styled("🔥 关键路径分析: ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
    ]));
    
    use std::collections::HashMap;
    let mut cp_counts: HashMap<(String, String), usize> = HashMap::new();
    for (from, to, _) in &report.critical_path_edges {
        *cp_counts.entry((from.clone(), to.clone())).or_insert(0) += 1;
    }
    let mut cp_sorted: Vec<_> = cp_counts.into_iter().collect();
    cp_sorted.sort_by(|a, b| b.1.cmp(&a.1));
    
    for ((from, to), count) in cp_sorted.iter().take(3) {
        lines.push(Line::from(vec![
            Span::raw(format!("  • ")),
            Span::styled(from, Style::default().fg(Color::Blue)),
            Span::raw(" → "),
            Span::styled(to, Style::default().fg(Color::Blue)),
            Span::raw(format!(": 出现在 {} 条关键路径上", count)),
        ]));
    }

    if !report.recommendations.is_empty() {
        lines.push(Line::from(vec![Span::raw("")]));
        lines.push(Line::from(vec![
            Span::styled("💡 诊断建议: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
        ]));
        for rec in &report.recommendations {
            lines.push(Line::from(vec![
                Span::styled(format!("  {}\n", rec), Style::default().fg(Color::White)),
            ]));
        }
    }

    if let Some(bottleneck) = &report.bottleneck_candidate {
        lines.push(Line::from(vec![Span::raw("")]));
        lines.push(Line::from(vec![
            Span::styled("⚠️  主要瓶颈识别: ", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
        ]));
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {} → {} 是性能瓶颈，平均延迟 {:.1}ms，建议优先优化！",
                    bottleneck.from_service,
                    bottleneck.to_service,
                    bottleneck.avg_latency / 1000.0
                ),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
            ),
        ]));
    }

    lines
}

fn build_tree_content(app: &App) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();

    for (idx, tree) in app.trees.iter().enumerate() {
        let is_selected = idx == app.selected_trace;
        let style = if is_selected {
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Blue)
        };

        lines.push(Line::from(vec![
            Span::styled(
                format!("╔══ Trace {}: {} (total: {}ms, focus spans: {})",
                    idx + 1,
                    tree.trace_id,
                    tree.total_duration / 1000,
                    tree.focus_service_spans
                ),
                style,
            ),
        ]));

        if let Some(root) = &tree.root {
            render_tree_node(root, &mut lines, 0, Vec::new(), is_selected, app.focus_service);
        }

        lines.push(Line::from(vec![Span::raw("╚════════════════════════════════════════")]));
        lines.push(Line::from(vec![Span::raw("")]));
    }

    lines
}

fn render_tree_node(
    node: &SpanNode,
    lines: &mut Vec<Line<'static>>,
    depth: usize,
    prefix: Vec<bool>,
    highlight: bool,
    focus_service: &str,
) {
    let mut spans: Vec<Span<'static>> = Vec::new();

    spans.push(Span::raw("║ "));

    for i in 0..depth {
        if i < prefix.len() {
            if prefix[i] {
                spans.push(Span::raw("   "));
            } else {
                spans.push(Span::styled("│  ", Style::default().fg(Color::DarkGray)));
            }
        }
    }

    if depth > 0 {
        let is_last = prefix.last().copied().unwrap_or(false);
        if is_last {
            spans.push(Span::styled("└── ", Style::default().fg(Color::DarkGray)));
        } else {
            spans.push(Span::styled("├── ", Style::default().fg(Color::DarkGray)));
        }
    }

    let service_style = if node.span.service_name == focus_service {
        Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Cyan)
    };

    let duration_ms = node.span.duration / 1000;
    let time_style = if node.is_slow {
        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Yellow)
    };

    spans.push(Span::styled(format!("[{}]", node.span.service_name), service_style));
    spans.push(Span::raw(" "));
    spans.push(Span::styled(&node.span.operation, Style::default().fg(Color::White)));
    spans.push(Span::raw(" "));
    spans.push(Span::styled(
        format!("({}ms, {:.1}%)", duration_ms, node.duration_percent),
        time_style,
    ));

    if node.is_slow {
        spans.push(Span::styled(" ⚠ SLOW", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)));
    }

    if highlight {
        spans.iter_mut().for_each(|s| {
            let mut style = s.style;
            style = style.add_modifier(Modifier::BOLD);
            s.style = style;
        });
    }

    lines.push(Line::from(spans));

    let child_count = node.children.len();
    for (i, child) in node.children.iter().enumerate() {
        let mut new_prefix = prefix.clone();
        new_prefix.push(i == child_count - 1);
        render_tree_node(child, lines, depth + 1, new_prefix, highlight, focus_service);
    }
}
