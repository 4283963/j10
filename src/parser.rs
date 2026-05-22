use serde::Deserialize;
use serde_json::Value;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use anyhow::Result;

#[derive(Debug, Clone)]
pub struct Span {
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service_name: String,
    pub operation: String,
    pub start_time: u64,
    pub duration: u64,
    pub tags: Option<HashMap<String, String>>,
}

fn parse_optional_string(value: &Value, key: &str) -> Option<String> {
    value.get(key)
        .and_then(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            _ => None,
        })
}

fn parse_required_string(value: &Value, key: &str) -> Option<String> {
    value.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn parse_u64(value: &Value, key: &str) -> Option<u64> {
    value.get(key)
        .and_then(|v| v.as_u64())
}

fn parse_span_from_value(value: &Value) -> Option<Span> {
    let trace_id = parse_required_string(value, "traceID")?;
    let span_id = parse_required_string(value, "spanID")?;
    let service_name = parse_required_string(value, "serviceName")?;
    let operation = parse_required_string(value, "operation")?;
    let start_time = parse_u64(value, "startTime")?;
    let duration = parse_u64(value, "duration")?;
    
    let parent_span_id = parse_optional_string(value, "parentSpanID");
    
    let tags = value.get("tags")
        .and_then(|v| v.as_object())
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| match v {
                    Value::String(s) => Some((k.clone(), s.clone())),
                    _ => None,
                })
                .collect()
        });
    
    Some(Span {
        trace_id,
        span_id,
        parent_span_id,
        service_name,
        operation,
        start_time,
        duration,
        tags,
    })
}

pub fn parse_spans_from_file(file_path: &str) -> Result<Vec<Span>> {
    let file = File::open(file_path)?;
    let reader = BufReader::new(file);
    let lines: Vec<String> = reader.lines().collect::<io::Result<Vec<_>>>()?;
    
    let spans: Vec<Span> = lines.par_iter()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            match serde_json::from_str::<Value>(line) {
                Ok(json_value) => {
                    match parse_span_from_value(&json_value) {
                        Some(span) => Some(span),
                        None => {
                            eprintln!("Warning: Missing required fields in line: {}", line);
                            None
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Warning: Invalid JSON in line: {}", e);
                    None
                }
            }
        })
        .collect();
    
    Ok(spans)
}

pub fn group_by_trace(spans: Vec<Span>) -> HashMap<String, Vec<Span>> {
    let mut trace_map: HashMap<String, Vec<Span>> = HashMap::new();
    for span in spans {
        trace_map.entry(span.trace_id.clone()).or_default().push(span);
    }
    trace_map
}
