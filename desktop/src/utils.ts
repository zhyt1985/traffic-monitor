export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return idx === 0 ? `${Math.round(val)} B` : `${val.toFixed(idx >= 2 ? 2 : 1)} ${units[idx]}`;
}

export function formatTimeLabel(unixSec: number, granularity: string): string {
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  if (granularity === "1d") {
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }
  if (granularity === "1h") {
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:00`;
  }
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function toDatetimeLocalValue(unixSec: number): string {
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function fromDatetimeLocalValue(val: string): number | null {
  const ms = Date.parse(val);
  return Number.isNaN(ms) ? null : Math.floor(ms / 1000);
}

export interface TimePreset {
  id: string;
  label: string;
  seconds: number;
}

export const TIME_PRESETS: TimePreset[] = [
  { id: "15m", label: "近 15 分钟", seconds: 15 * 60 },
  { id: "1h", label: "近 1 小时", seconds: 60 * 60 },
  { id: "24h", label: "近 24 小时", seconds: 24 * 60 * 60 },
  { id: "7d", label: "近 7 天", seconds: 7 * 24 * 60 * 60 },
  { id: "30d", label: "近 30 天", seconds: 30 * 24 * 60 * 60 },
];
