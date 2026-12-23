import type { MetricsSnapshot } from "./types";

export default function MetricsPanel({ metrics }: { metrics: MetricsSnapshot | null }) {
  const samples = metrics ? visibleSamples(metrics) : [];
  return (
    <div className="metrics">
      <div className="gauges">
        <Gauge label="CPU" value={metrics?.cpu ?? null} color="#68aef8" />
        <Gauge label="内存" value={metrics?.memory ?? null} color="#63d8cf" />
      </div>
      <div className="specs">
        {metrics?.cpuCores ?? "—"}核 · 内存 {formatGb(metrics?.memoryGb ?? null)} · 硬盘 {formatGb(metrics?.diskGb ?? null)}
      </div>
      <Spark label="CPU" color="#68aef8" values={samples.map((item) => item.cpu)} />
      <Spark label="内存" color="#63d8cf" values={samples.map((item) => item.memory)} />
      <div className="metric-axis">
        <span>{samples[0] ? formatClock(samples[0].t) : "—"}</span>
        <span>{axisSpan(samples)}</span>
        <span>{samples.length ? "现在" : "—"}</span>
      </div>
    </div>
  );
}

function Gauge({ label, value, color }: { label: string; value: number | null; color: string }) {
  const radius = 28;
  const length = Math.PI * radius;
  const shown = value == null ? 0 : Math.max(0, Math.min(100, value));
  const filled = (shown / 100) * length;
  return (
    <div className="gauge">
      <svg viewBox="0 0 80 52" width="92" height="60">
        <path d="M12 44 A28 28 0 0 1 68 44" fill="none" stroke="#24364f" strokeWidth="7" strokeLinecap="round" />
        <path
          d="M12 44 A28 28 0 0 1 68 44"
          fill="none"
          stroke={color}
          strokeWidth="7"
          strokeLinecap="round"
          strokeDasharray={`${filled} ${length}`}
        />
      </svg>
      <b>{value == null ? "—" : `${value.toFixed(0)}%`}</b>
      <span>{label}</span>
    </div>
  );
}

function Spark({ label, color, values }: { label: string; color: string; values: number[] }) {
  const width = 220;
  const height = 42;
  const points = values
    .map((value, index) => {
      const x = values.length <= 1 ? 0 : (index / (values.length - 1)) * width;
      const y = height - (Math.max(0, Math.min(100, value)) / 100) * (height - 4) - 2;
      return `${x},${y}`;
    })
    .join(" ");
  return (
    <div className="spark">
      <span>{label}</span>
      <svg viewBox={`0 0 ${width} ${height}`} width="100%" height={height} preserveAspectRatio="none">
        {values.length > 1 && <polyline points={points} fill="none" stroke={color} strokeWidth="1.6" />}
      </svg>
    </div>
  );
}

function visibleSamples(metrics: MetricsSnapshot) {
  const end = metrics.samples[metrics.samples.length - 1]?.t ?? Date.now();
  const start = Math.max(metrics.startedAt, end - 6 * 60 * 60 * 1000);
  const windowed = metrics.samples.filter((item) => item.t >= start);
  if (windowed.length <= 120) return windowed;
  const step = (windowed.length - 1) / 119;
  return Array.from({ length: 120 }, (_, index) => windowed[Math.round(index * step)]);
}

function axisSpan(samples: { t: number }[]) {
  if (samples.length < 2) return "";
  const minutes = Math.max(1, Math.round((samples[samples.length - 1].t - samples[0].t) / 60000));
  if (minutes < 60) return `${minutes} 分钟`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest ? `${hours} 小时 ${rest} 分` : `${hours} 小时`;
}

function formatClock(value: number) {
  return new Date(value).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

function formatGb(value: number | null) {
  if (value == null) return "—";
  return `${value.toFixed(1)} GB`;
}
