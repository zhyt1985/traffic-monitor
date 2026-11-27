# Traffic Monitor Desktop (Phase 3 — Tauri v2 + React + ECharts)

跨平台桌面客户端，直连 `daemon` 写入的 SQLite WAL 数据库（只读并发，不阻塞后台采集，无需 root 权限），提供时间范围统计、交互式趋势图、双视角总盘对账与软件/域名双向交叉下钻。

## 核心功能

- **时间范围查询与三层自动路由**：快捷预设（近 15 分钟 / 1 小时 / 24 小时 / 7 天 / 30 天）+ 自定义起止时间，后端自动路由至 `traffic_1m` / `traffic_1h` / `traffic_1d`。
- **双视角 KPI 看板**：同步展示「应用真实总流量（已去重）」「VPN / 代理流量占比」「物理网卡总盘（外网对账）」「已去重代理镜像/转发流量」。
- **ECharts 趋势图**：支持「按链路拆分（VPN/TUN · LOOP · PHYS）」与「按上下行（RX · TX）」切换，支持滚轮缩放与滑块刷选峰值区间。
- **双向交叉下钻**：点击任意软件可下钻查看其访问的全部域名与进程；点击任意域名可反向排查访问该域名的所有软件；支持按链路类型与 Fake-IP 筛选。
- **一键演示数据**：无需先启动 `sudo daemon`，点击右上角「生成演示数据」即可写入本地 `demo.db` 预览全部图表与下钻交互。

## 本地安装与启动

```bash
cd desktop

# 1. 安装前端依赖
npm install

# 2. 启动 Tauri v2 桌面端开发模式（会自动编译 src-tauri 并打开桌面窗口）
npm run tauri dev

# 3. 也可以仅启动浏览器预览模式（内置模拟数据）
npm run dev
```

如需连接真实采集数据，在另一个终端运行守护进程即可（桌面端默认自动探测 `../daemon/traffic.db` 与 `../daemon/test.db`）：

```bash
cd daemon
sudo ./target/release/traffic-monitor-daemon run --db ./traffic.db --iface pktap,all --flush-sec 5
```
