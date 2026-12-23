//! Session-scoped CPU and memory samples from a connected Linux host.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use russh::client::Handle;
use russh::ChannelMsg;
use serde::Serialize;
use tokio::time::timeout;

use crate::ssh::ClientHandler;

const SAMPLE_COMMAND: &str = "head -n 1 /proc/stat; grep -E '^(MemTotal|MemAvailable|MemFree|Buffers|Cached):' /proc/meminfo; echo ---; nproc; df -Pk / | awk 'NR==2 {print $2}'; ps -eo pcpu=,pmem=,comm= --no-headers";
const MAX_AGE_MS: u64 = 6 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug)]
pub struct CpuTimes {
    idle: u64,
    total: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricPoint {
    pub t: u64,
    pub cpu: f32,
    pub memory: f32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessUsage {
    pub name: String,
    pub cpu: f32,
    pub memory: f32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsSnapshot {
    pub started_at: u64,
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    pub cpu_cores: Option<u32>,
    pub memory_gb: Option<f32>,
    pub disk_gb: Option<f32>,
    pub processes: Vec<ProcessUsage>,
    pub samples: Vec<MetricPoint>,
}

pub struct SampleResult {
    pub point: MetricPoint,
    pub cpu_times: CpuTimes,
    pub cpu_cores: u32,
    pub memory_gb: f32,
    pub disk_gb: f32,
    pub processes: Vec<ProcessUsage>,
}

pub struct MetricsSession {
    pub started_at: u64,
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub prev_cpu: Option<CpuTimes>,
    pub cpu_cores: Option<u32>,
    pub memory_gb: Option<f32>,
    pub disk_gb: Option<f32>,
    pub processes: Vec<ProcessUsage>,
    pub samples: VecDeque<MetricPoint>,
}

impl MetricsSession {
    pub fn new(stop: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        Self {
            started_at: now_ms(),
            stop,
            prev_cpu: None,
            cpu_cores: None,
            memory_gb: None,
            disk_gb: None,
            processes: Vec::new(),
            samples: VecDeque::new(),
        }
    }

    pub fn push(&mut self, point: MetricPoint) {
        self.samples.push_back(point);
        let cutoff = now_ms().saturating_sub(MAX_AGE_MS);
        while self.samples.front().is_some_and(|sample| sample.t < cutoff) {
            self.samples.pop_front();
        }
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        let last = self.samples.back();
        MetricsSnapshot {
            started_at: self.started_at,
            cpu: last.map(|sample| sample.cpu),
            memory: last.map(|sample| sample.memory),
            cpu_cores: self.cpu_cores,
            memory_gb: self.memory_gb,
            disk_gb: self.disk_gb,
            processes: self.processes.clone(),
            samples: self.samples.iter().cloned().collect(),
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

pub async fn sample(
    handle: &Handle<ClientHandler>,
    prev: Option<CpuTimes>,
) -> Result<SampleResult, String> {
    let mut text = read_proc(handle).await?;
    let first = parse_cpu(&text)?;
    let previous = if let Some(previous) = prev {
        previous
    } else {
        tokio::time::sleep(Duration::from_millis(250)).await;
        text = read_proc(handle).await?;
        first
    };
    let cpu = parse_cpu(&text)?;
    let memory = parse_memory(&text)?;
    let usage = cpu_usage(previous, cpu).unwrap_or(0.0);
    let specs = parse_specs(&text)?;
    Ok(SampleResult {
        point: MetricPoint {
            t: now_ms(),
            cpu: usage,
            memory,
        },
        cpu_times: cpu,
        cpu_cores: specs.0,
        memory_gb: specs.1,
        disk_gb: specs.2,
        processes: specs.3,
    })
}

async fn read_proc(handle: &Handle<ClientHandler>) -> Result<String, String> {
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|_| "无法读取服务器状态，连接可能已中断".to_string())?;
    channel
        .exec(true, SAMPLE_COMMAND)
        .await
        .map_err(|_| "无法读取服务器状态，连接可能已中断".to_string())?;
    let mut output = Vec::new();
    let finished = timeout(Duration::from_secs(8), async {
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Data { data }) => output.extend_from_slice(&data),
                Some(ChannelMsg::ExtendedData { data, .. }) => output.extend_from_slice(&data),
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
    })
    .await;
    if finished.is_err() {
        return Err("读取服务器状态超时".into());
    }
    String::from_utf8(output).map_err(|_| "服务器状态数据无法识别".into())
}

pub fn parse_cpu(text: &str) -> Result<CpuTimes, String> {
    let line = text
        .lines()
        .find(|line| line.starts_with("cpu "))
        .ok_or_else(|| "服务器没有返回 CPU 数据".to_string())?;
    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|part| part.parse().ok())
        .collect();
    if values.len() < 4 {
        return Err("服务器 CPU 数据不完整".into());
    }
    let idle = values[3] + values.get(4).copied().unwrap_or(0);
    let total = values.iter().sum();
    Ok(CpuTimes { idle, total })
}

pub fn parse_memory(text: &str) -> Result<f32, String> {
    let mut total = None;
    let mut available = None;
    let mut free = 0u64;
    let mut buffers = 0u64;
    let mut cached = 0u64;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap_or("");
        let value = parts.next().and_then(|part| part.parse::<u64>().ok());
        match (key, value) {
            ("MemTotal:", Some(value)) => total = Some(value),
            ("MemAvailable:", Some(value)) => available = Some(value),
            ("MemFree:", Some(value)) => free = value,
            ("Buffers:", Some(value)) => buffers = value,
            ("Cached:", Some(value)) => cached = value,
            _ => {}
        }
    }
    let total = total.ok_or_else(|| "服务器没有返回内存数据".to_string())?;
    if total == 0 {
        return Err("服务器内存数据无效".into());
    }
    let available = available.unwrap_or(free + buffers + cached).min(total);
    let used = total - available;
    Ok(round_percent(used as f32 * 100.0 / total as f32))
}

pub fn cpu_usage(prev: CpuTimes, next: CpuTimes) -> Option<f32> {
    let total = next.total.saturating_sub(prev.total);
    let idle = next.idle.saturating_sub(prev.idle);
    if total == 0 {
        return None;
    }
    let busy = total.saturating_sub(idle) as f32 * 100.0 / total as f32;
    Some(round_percent(busy.clamp(0.0, 100.0)))
}

fn parse_specs(text: &str) -> Result<(u32, f32, f32, Vec<ProcessUsage>), String> {
    let mut after = false;
    let mut cores = None;
    let mut disk_kb = None;
    let mut processes = Vec::new();
    let memory_kb = text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        if parts.next() == Some("MemTotal:") {
            parts.next().and_then(|value| value.parse::<u64>().ok())
        } else {
            None
        }
    });
    for line in text.lines() {
        if line.trim() == "---" {
            after = true;
            continue;
        }
        if !after {
            continue;
        }
        if cores.is_none() {
            cores = line.trim().parse::<u32>().ok();
            continue;
        }
        if disk_kb.is_none() {
            disk_kb = line.trim().parse::<u64>().ok();
            continue;
        }
        if let Some(process) = parse_process(line) {
            processes.push(process);
        }
    }
    let cores = cores
        .filter(|value| *value > 0)
        .ok_or_else(|| "服务器没有返回 CPU 核心数".to_string())?;
    let memory_kb = memory_kb.ok_or_else(|| "服务器没有返回内存容量".to_string())?;
    let disk_kb = disk_kb.ok_or_else(|| "服务器没有返回硬盘容量".to_string())?;
    processes.sort_by(|left, right| {
        let left_score = left.cpu.max(left.memory);
        let right_score = right.cpu.max(right.memory);
        right_score
            .partial_cmp(&left_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    processes.truncate(5);
    Ok((
        cores,
        round_gb(memory_kb as f32 / 1024.0 / 1024.0),
        round_gb(disk_kb as f32 / 1024.0 / 1024.0),
        processes,
    ))
}

fn parse_process(line: &str) -> Option<ProcessUsage> {
    let mut parts = line.split_whitespace();
    let cpu = parts.next()?.parse::<f32>().ok()?;
    let memory = parts.next()?.parse::<f32>().ok()?;
    let name = parts.collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return None;
    }
    Some(ProcessUsage {
        name,
        cpu: round_percent(cpu),
        memory: round_percent(memory),
    })
}

fn round_percent(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

fn round_gb(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str =
        "cpu  100 0 50 800 50 0 0 0 0 0\nMemTotal: 1000 kB\nMemAvailable: 250 kB\n";

    #[test]
    fn parses_cpu_and_memory() {
        let cpu = parse_cpu(SAMPLE).unwrap();
        assert_eq!(cpu.idle, 850);
        assert_eq!(cpu.total, 1000);
        assert_eq!(parse_memory(SAMPLE).unwrap(), 75.0);
    }

    #[test]
    fn computes_cpu_usage_between_samples() {
        let prev = CpuTimes {
            idle: 850,
            total: 1000,
        };
        let next = CpuTimes {
            idle: 900,
            total: 1200,
        };
        assert_eq!(cpu_usage(prev, next), Some(75.0));
    }

    #[test]
    fn falls_back_when_mem_available_is_missing() {
        let text =
            "cpu  1 0 1 1\nMemTotal: 1000 kB\nMemFree: 100 kB\nBuffers: 50 kB\nCached: 150 kB\n";
        assert_eq!(parse_memory(text).unwrap(), 70.0);
    }

    #[test]
    fn parses_specs_and_top_processes() {
        let text = "\
cpu  1 0 1 1
MemTotal: 2097152 kB
MemAvailable: 1000 kB
---
4
41943040
 12.5  1.0 sshd
  1.0 40.0 java
  3.0  2.0 bash
  0.2  0.1 cron
  8.0  0.4 nginx
  0.1  0.1 sleep
";
        let (cores, memory_gb, disk_gb, processes) = parse_specs(text).unwrap();
        assert_eq!(cores, 4);
        assert_eq!(memory_gb, 2.0);
        assert_eq!(disk_gb, 40.0);
        assert_eq!(processes.len(), 5);
        assert_eq!(processes[0].name, "java");
        assert_eq!(processes[1].name, "sshd");
    }
}
