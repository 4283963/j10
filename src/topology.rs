use crate::parser::Span;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct SpanNode {
    pub span: Span,
    pub children: Vec<SpanNode>,
    pub depth: usize,
    pub duration_percent: f64,
    pub is_slow: bool,
}

#[derive(Debug, Clone)]
pub struct TraceTree {
    pub trace_id: String,
    pub root: Option<SpanNode>,
    pub total_duration: u64,
    pub focus_service_spans: usize,
}

const SLOW_THRESHOLD_MS: u64 = 500;

pub fn build_trace_tree(
    spans: Vec<Span>,
    focus_service: &str,
) -> TraceTree {
    let trace_id = spans.first().map(|s| s.trace_id.clone()).unwrap_or_default();
    
    let mut span_map: HashMap<String, Span> = HashMap::new();
    let mut children_map: HashMap<String, Vec<String>> = HashMap::new();
    
    for span in &spans {
        span_map.insert(span.span_id.clone(), span.clone());
        if let Some(parent_id) = &span.parent_span_id {
            children_map.entry(parent_id.clone()).or_default().push(span.span_id.clone());
        }
    }
    
    let root_span_id = spans.iter()
        .find(|s| s.parent_span_id.is_none())
        .map(|s| s.span_id.clone());
    
    let total_duration = spans.iter().map(|s| s.duration).max().unwrap_or(0);
    
    let focus_service_spans = spans.iter()
        .filter(|s| s.service_name == focus_service)
        .count();
    
    let root = root_span_id.and_then(|root_id| {
        build_node(&root_id, &span_map, &children_map, 0, total_duration)
    });
    
    TraceTree {
        trace_id,
        root,
        total_duration,
        focus_service_spans,
    }
}

fn build_node(
    span_id: &str,
    span_map: &HashMap<String, Span>,
    children_map: &HashMap<String, Vec<String>>,
    depth: usize,
    total_duration: u64,
) -> Option<SpanNode> {
    let span = span_map.get(span_id)?.clone();
    
    let duration_percent = if total_duration > 0 {
        (span.duration as f64 / total_duration as f64) * 100.0
    } else {
        0.0
    };
    
    let is_slow = span.duration >= SLOW_THRESHOLD_MS * 1000;
    
    let child_ids = children_map.get(span_id).cloned().unwrap_or_default();
    let mut children: Vec<SpanNode> = Vec::new();
    
    for child_id in child_ids {
        if let Some(child_node) = build_node(
            &child_id,
            span_map,
            children_map,
            depth + 1,
            total_duration,
        ) {
            children.push(child_node);
        }
    }
    
    children.sort_by_key(|c| c.span.start_time);
    
    Some(SpanNode {
        span,
        children,
        depth,
        duration_percent,
        is_slow,
    })
}

pub fn collect_all_nodes<'a>(node: &'a SpanNode, nodes: &mut Vec<&'a SpanNode>) {
    nodes.push(node);
    for child in &node.children {
        collect_all_nodes(child, nodes);
    }
}
