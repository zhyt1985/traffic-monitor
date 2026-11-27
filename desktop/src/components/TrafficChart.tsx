import { useEffect, useRef, useState } from "react";
import * as echarts from "echarts";
import type { TimeSeriesPoint } from "../types";
import { formatBytes, formatTimeLabel } from "../utils";

interface Props {
  series: TimeSeriesPoint[];
  granularity: string;
  onRangeSelect?: (startTs: number, endTs: number) => void;
}

function areaGradient(topColor: string, bottomColor: string) {
  return new echarts.graphic.LinearGradient(0, 0, 0, 1, [
    { offset: 0, color: topColor },
    { offset: 1, color: bottomColor },
  ]);
}

export function TrafficChart({ series, granularity, onRangeSelect }: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const chartRef = useRef<echarts.ECharts | null>(null);
  const [mode, setMode] = useState<"route" | "iface" | "direction">("route");

  useEffect(() => {
    if (!containerRef.current) return;
    const chart = echarts.init(containerRef.current);
    chartRef.current = chart;

    const onResize = () => chart.resize();
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("resize", onResize);
      chart.dispose();
      chartRef.current = null;
    };
  }, []);

  useEffect(() => {
    const chart = chartRef.current;
    if (!chart) return;

    const labels = series.map((p) => formatTimeLabel(p.ts, granularity));
    const isDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches;
    const textColor = isDark ? "#94a3b8" : "#64748b";
    const splitColor = isDark ? "rgba(255,255,255,0.06)" : "rgba(15,23,42,0.06)";

    const chartSeries: echarts.SeriesOption[] =
      mode === "route"
        ? [
            {
              name: "VPN 套餐 (Proxy)",
              type: "line",
              smooth: 0.35,
              showSymbol: false,
              lineStyle: { width: 2.2 },
              areaStyle: {
                color: areaGradient("rgba(239, 68, 68, 0.32)", "rgba(239, 68, 68, 0.02)"),
              },
              itemStyle: { color: "#ef4444" },
              data: series.map((p) => p.proxy_bytes),
            },
            {
              name: "直连 (DIRECT)",
              type: "line",
              smooth: 0.35,
              showSymbol: false,
              lineStyle: { width: 2.2 },
              areaStyle: {
                color: areaGradient("rgba(16, 185, 129, 0.28)", "rgba(16, 185, 129, 0.02)"),
              },
              itemStyle: { color: "#10b981" },
              data: series.map((p) => p.direct_bytes),
            },
          ]
        : mode === "iface"
        ? [
            {
              name: "VPN / TUN",
              type: "line",
              stack: "total",
              smooth: 0.35,
              showSymbol: false,
              areaStyle: {
                color: areaGradient("rgba(59, 130, 246, 0.28)", "rgba(59, 130, 246, 0.02)"),
              },
              itemStyle: { color: "#3b82f6" },
              data: series.map((p) => p.vpn_bytes),
            },
            {
              name: "本地代理 (LOOP)",
              type: "line",
              stack: "total",
              smooth: 0.35,
              showSymbol: false,
              areaStyle: {
                color: areaGradient("rgba(139, 92, 246, 0.26)", "rgba(139, 92, 246, 0.02)"),
              },
              itemStyle: { color: "#8b5cf6" },
              data: series.map((p) => p.loop_bytes),
            },
            {
              name: "物理直连 (PHYS)",
              type: "line",
              stack: "total",
              smooth: 0.35,
              showSymbol: false,
              areaStyle: {
                color: areaGradient("rgba(16, 185, 129, 0.24)", "rgba(16, 185, 129, 0.02)"),
              },
              itemStyle: { color: "#10b981" },
              data: series.map((p) => p.phys_bytes),
            },
          ]
        : [
            {
              name: "下行 (RX)",
              type: "line",
              smooth: 0.35,
              showSymbol: false,
              areaStyle: {
                color: areaGradient("rgba(37, 99, 235, 0.26)", "rgba(37, 99, 235, 0.02)"),
              },
              itemStyle: { color: "#2563eb" },
              data: series.map((p) => p.rx_bytes),
            },
            {
              name: "上行 (TX)",
              type: "line",
              smooth: 0.35,
              showSymbol: false,
              areaStyle: {
                color: areaGradient("rgba(245, 158, 11, 0.24)", "rgba(245, 158, 11, 0.02)"),
              },
              itemStyle: { color: "#f59e0b" },
              data: series.map((p) => p.tx_bytes),
            },
          ];

    chart.setOption(
      {
        tooltip: {
          trigger: "axis",
          backgroundColor: isDark ? "#1e293b" : "#ffffff",
          borderColor: isDark ? "rgba(255,255,255,0.1)" : "rgba(15,23,42,0.08)",
          textStyle: { color: isDark ? "#e2e8f0" : "#0f172a", fontSize: 12 },
          formatter: (params: unknown) => {
            const list = Array.isArray(params) ? params : [];
            if (!list.length) return "";
            const header = `<div style="margin-bottom:4px;font-weight:600">${list[0].axisValue}</div>`;
            const lines = list.map(
              (item: { marker?: string; seriesName?: string; value?: number }) =>
                `${item.marker ?? ""} ${item.seriesName}: <b>${formatBytes(Number(item.value ?? 0))}</b>`
            );
            return header + lines.join("<br/>");
          },
        },
        legend: {
          top: 0,
          right: 8,
          icon: "circle",
          itemWidth: 8,
          itemHeight: 8,
          textStyle: { color: textColor, fontSize: 12 },
        },
        grid: { left: 66, right: 18, top: 32, bottom: 44 },
        xAxis: {
          type: "category",
          boundaryGap: false,
          data: labels,
          axisLine: { lineStyle: { color: splitColor } },
          axisTick: { show: false },
          axisLabel: { color: textColor, fontSize: 11 },
        },
        yAxis: {
          type: "value",
          splitLine: { lineStyle: { color: splitColor } },
          axisLabel: {
            color: textColor,
            fontSize: 11,
            formatter: (v: number) => formatBytes(v),
          },
        },
        dataZoom: [
          { type: "inside" },
          { type: "slider", height: 16, bottom: 4, borderColor: "transparent" },
        ],
        series: chartSeries,
      },
      true
    );

    chart.off("datazoom");
    if (onRangeSelect && series.length > 1) {
      chart.on("datazoom", () => {
        const opt = chart.getOption() as {
          dataZoom?: Array<{ startValue?: number; endValue?: number }>;
        };
        const dz = opt.dataZoom?.[0];
        if (dz && typeof dz.startValue === "number" && typeof dz.endValue === "number") {
          const sIdx = Math.max(0, Math.min(series.length - 1, Math.floor(dz.startValue)));
          const eIdx = Math.max(0, Math.min(series.length - 1, Math.ceil(dz.endValue)));
          if (eIdx > sIdx) {
            onRangeSelect(series[sIdx].ts, series[eIdx].ts);
          }
        }
      });
    }
  }, [series, granularity, mode, onRangeSelect]);

  return (
    <section className="card chart-card">
      <div className="card-header">
        <div>
          <h2>流量趋势（粒度：{granularity}）</h2>
          <span className="muted">滚轮缩放或拖动底部滑块可精准定位峰值区间</span>
        </div>
        <div className="segmented">
          <button
            className={mode === "route" ? "active" : ""}
            onClick={() => setMode("route")}
          >
            按套餐 / 直连
          </button>
          <button
            className={mode === "iface" ? "active" : ""}
            onClick={() => setMode("iface")}
          >
            按网卡入口
          </button>
          <button
            className={mode === "direction" ? "active" : ""}
            onClick={() => setMode("direction")}
          >
            按上下行
          </button>
        </div>
      </div>
      <div ref={containerRef} className="chart-canvas" />
    </section>
  );
}
