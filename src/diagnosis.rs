use crate::topology::{SpanNode, TraceTree};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct EdgeLatency {
    pub from_service: String,
    pub to_service: String,
    pub total_latency: u64,
    pub call_count: usize,
    pub avg_latency: f64,
    pub variance: f64,
    pub max_latency: u64,
    pub critical_path_count: usize,
}

#[derive(Debug, Clone)]
pub struct DiagnosisReport {
    pub total_traces: usize,
    pub total_spans: usize,
    pub slow_traces: usize,
    pub avg_trace_duration: f64,
    pub p95_trace_duration: u64,
    pub edge_latencies: Vec<EdgeLatency>,
    pub critical_path_edges: Vec<(String, String, u64)>,
    pub bottleneck_candidate: Option<EdgeLatency>,
    pub recommendations: Vec<String>,
}

pub fn analyze_traces(trees: &[TraceTree]) -> DiagnosisReport {
    let total_traces = trees.len();
    let mut total_spans = 0;
    let mut slow_traces = 0;
    let mut trace_durations: Vec<u64> = Vec::new();
    
    let mut edge_stats: HashMap<(String, String), EdgeStats> = HashMap::new();
    let mut critical_path_edges: Vec<(String, String, u64)> = Vec::new();
    
    for tree in trees {
        total_spans += count_spans(&tree.root);
        trace_durations.push(tree.total_duration);
        
        if tree.total_duration > 500_000 {
            slow_traces += 1;
        }
        
        if let Some(root) = &tree.root {
            let critical_path = find_critical_path(root);
            let services: Vec<String> = critical_path.iter()
                .map(|n| n.span.service_name.clone())
                .collect();
            
            for window in services.windows(2) {
                let from = &window[0];
                let to = &window[1];
                let key = (from.clone(), to.clone());
                
                let stats = edge_stats.entry(key).or_insert_with(EdgeStats::default);
                let edge_latency = find_edge_latency(&critical_path, from, to);
                stats.add_latency(edge_latency);
            }
            
            for window in critical_path.windows(2) {
                let latency = window[1].span.start_time.saturating_sub(
                    window[0].span.start_time + window[0].span.duration
                );
                critical_path_edges.push((
                    window[0].span.service_name.clone(),
                    window[1].span.service_name.clone(),
                    latency,
                ));
            }
        }
    }
    
    let avg_trace_duration = if total_traces > 0 {
        trace_durations.iter().sum::<u64>() as f64 / total_traces as f64
    } else {
        0.0
    };
    
    let p95_trace_duration = calculate_p95(&mut trace_durations);
    
    let mut edge_latencies: Vec<EdgeLatency> = edge_stats.into_iter()
        .map(|((from, to), stats)| EdgeLatency {
            from_service: from,
            to_service: to,
            total_latency: stats.total_latency,
            call_count: stats.call_count,
            avg_latency: stats.total_latency as f64 / stats.call_count as f64,
            variance: stats.variance(),
            max_latency: stats.max_latency,
            critical_path_count: stats.critical_path_count,
        })
        .collect();
    
    edge_latencies.sort_by(|a, b| {
        b.avg_latency.partial_cmp(&a.avg_latency).unwrap_or(std::cmp::Ordering::Equal)
    });
    
    let bottleneck_candidate = edge_latencies.iter()
        .filter(|e| e.avg_latency > 100_000.0 && e.variance > 5000.0)
        .max_by(|a, b| a.avg_latency.partial_cmp(&b.avg_latency).unwrap_or(std::cmp::Ordering::Equal))
        .cloned();
    
    let mut recommendations = Vec::new();
    if let Some(bottleneck) = &bottleneck_candidate {
        recommendations.push(format!(
            "⚠️  主要瓶颈: {} → {} 的网络调用平均耗时 {:.1}ms，方差 {:.1}，建议优化",
            bottleneck.from_service,
            bottleneck.to_service,
            bottleneck.avg_latency / 1000.0,
            bottleneck.variance / 1_000_000.0
        ));
        if bottleneck.max_latency > 500_000 {
            recommendations.push(format!(
                "   最大单次延迟达 {}ms，存在严重的网络抖动",
                bottleneck.max_latency / 1000
            ));
        }
    }
    
    if slow_traces as f64 / total_traces as f64 > 0.3 {
        recommendations.push(format!(
            "📊 {:.1}% 的链路响应超时 (>500ms)，建议排查整体架构",
            slow_traces as f64 / total_traces as f64 * 100.0
        ));
    }
    
    let mut slow_services: HashMap<String, usize> = HashMap::new();
    for tree in trees {
        if let Some(root) = &tree.root {
            count_slow_services(root, &mut slow_services);
        }
    }
    let mut slow_service_list: Vec<_> = slow_services.into_iter().collect();
    slow_service_list.sort_by(|a, b| b.1.cmp(&a.1));
    if let Some((service, count)) = slow_service_list.first() {
        recommendations.push(format!(
            "🔍 服务 [{}] 出现 {} 次慢调用，是性能热点",
            service, count
        ));
    }
    
    DiagnosisReport {
        total_traces,
        total_spans,
        slow_traces,
        avg_trace_duration,
        p95_trace_duration,
        edge_latencies,
        critical_path_edges,
        bottleneck_candidate,
        recommendations,
    }
}

#[derive(Default)]
struct EdgeStats {
    total_latency: u64,
    call_count: usize,
    max_latency: u64,
    latencies: Vec<u64>,
    critical_path_count: usize,
}

impl EdgeStats {
    fn add_latency(&mut self, latency: u64) {
        self.total_latency += latency;
        self.call_count += 1;
        self.max_latency = self.max_latency.max(latency);
        self.latencies.push(latency);
        self.critical_path_count += 1;
    }
    
    fn variance(&self) -> f64 {
        if self.call_count < 2 {
            return 0.0;
        }
        let mean = self.total_latency as f64 / self.call_count as f64;
        let sum_sq: f64 = self.latencies.iter()
            .map(|&x| (x as f64 - mean).powi(2))
            .sum();
        sum_sq / self.call_count as f64
    }
}

fn count_spans(node: &Option<SpanNode>) -> usize {
    match node {
        Some(n) => 1 + n.children.iter().map(|c| count_spans(&Some(c.clone()))).sum::<usize>(),
        None => 0,
    }
}

fn find_critical_path(node: &SpanNode) -> Vec<SpanNode> {
    if node.children.is_empty() {
        return vec![node.clone()];
    }
    
    let mut longest_path = Vec::new();
    let mut max_duration = 0;
    
    for child in &node.children {
        let child_path = find_critical_path(child);
        let path_duration: u64 = child_path.iter().map(|n| n.span.duration).sum();
        if path_duration > max_duration {
            max_duration = path_duration;
            longest_path = child_path;
        }
    }
    
    let mut result = vec![node.clone()];
    result.extend(longest_path);
    result
}

fn find_edge_latency(path: &[SpanNode], from: &str, to: &str) -> u64 {
    for window in path.windows(2) {
        if window[0].span.service_name == from && window[1].span.service_name == to {
            return window[1].span.start_time.saturating_sub(
                window[0].span.start_time + window[0].span.duration
            );
        }
    }
    0
}

fn calculate_p95(durations: &mut Vec<u64>) -> u64 {
    if durations.is_empty() {
        return 0;
    }
    durations.sort();
    let idx = (durations.len() as f64 * 0.95) as usize;
    durations[idx.min(durations.len() - 1)]
}

fn count_slow_services(node: &SpanNode, counts: &mut HashMap<String, usize>) {
    if node.is_slow {
        *counts.entry(node.span.service_name.clone()).or_insert(0) += 1;
    }
    for child in &node.children {
        count_slow_services(child, counts);
    }
}

pub fn print_diagnosis_report(report: &DiagnosisReport) {
    println!("\n{}", "═".repeat(80));
    println!("{}", "📋 核心链路瓶颈自动诊断报告".to_string());
    println!("{}", "═".repeat(80));
    
    println!("\n📊 总体统计:");
    println!("  总链路数: {}", report.total_traces);
    println!("  总 Span 数: {}", report.total_spans);
    println!("  慢链路数 (>500ms): {} ({:.1}%)", 
        report.slow_traces,
        if report.total_traces > 0 {
            report.slow_traces as f64 / report.total_traces as f64 * 100.0
        } else { 0.0 }
    );
    println!("  平均链路耗时: {:.1}ms", report.avg_trace_duration / 1000.0);
    println!("  P95 链路耗时: {}ms", report.p95_trace_duration / 1000);
    
    println!("\n🌐 服务间调用延迟分析 (Top 5):");
    println!("{:<20} {:<20} {:>12} {:>10} {:>12} {:>10}", 
        "FROM", "TO", "AVG(ms)", "COUNT", "MAX(ms)", "VAR");
    println!("{}", "─".repeat(80));
    
    for edge in report.edge_latencies.iter().take(5) {
        let avg_ms = edge.avg_latency / 1000.0;
        let max_ms = edge.max_latency / 1000;
        let var = edge.variance / 1_000_000.0;
        
        let highlight = avg_ms > 100.0;
        if highlight {
            print!("\x1b[31m");
        }
        println!("{:<20} {:<20} {:>12.1} {:>10} {:>12} {:>10.1}", 
            edge.from_service,
            edge.to_service,
            avg_ms,
            edge.call_count,
            max_ms,
            var
        );
        if highlight {
            print!("\x1b[0m");
        }
    }
    
    println!("\n🔥 关键路径分析:");
    let mut cp_counts: HashMap<(String, String), usize> = HashMap::new();
    for (from, to, _) in &report.critical_path_edges {
        *cp_counts.entry((from.clone(), to.clone())).or_insert(0) += 1;
    }
    let mut cp_sorted: Vec<_> = cp_counts.into_iter().collect();
    cp_sorted.sort_by(|a, b| b.1.cmp(&a.1));
    
    for ((from, to), count) in cp_sorted.iter().take(3) {
        println!("  {} → {}: 出现在 {} 条关键路径上", from, to, count);
    }
    
    if !report.recommendations.is_empty() {
        println!("\n💡 诊断建议:");
        for rec in &report.recommendations {
            println!("  {}", rec);
        }
    }
    
    println!("\n{}", "═".repeat(80));
}
