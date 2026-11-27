# Traffic Monitor

跨平台（macOS & Windows）本机网络流量监控桌面软件，专注解决 **VPN / TUN 虚拟网卡穿透、代理双视角去重、应用与域名精准归因，以及真实 VPN 套餐流量（Proxy 节点 vs DIRECT 直连）拆分**。

## 核心特性

- **全链路内核级采集（`daemon/`，Rust）**：
  - macOS 基于原生 `libpcap (pktap,all)` + `libproc` 捕获物理网卡（`en*`）、VPN/TUN（`utun*`）与本地代理回环（`lo0`），自动归因至应用（`.app`）与进程（PID）。
  - 支持 DNS（含 `198.18.0.0/15` Fake-IP）、TLS SNI、HTTP `Host`/`CONNECT`、SOCKS5 域名还原，以及代理内核镜像流量双视角去重。
  - **Clash Verge (Mihomo) 自动直连**：优先自动探测内置 Unix Socket（`/var/run/clash-verge-service/users/*/verge-mihomo.sock`），回退探测 `localhost:9097` / `9090`，精准拆分每个软件的 **真实 VPN 套餐消耗（`proxy_bytes`）** 与 **直连流量（`direct_bytes`）**。
  - SQLite WAL 三层自动降采样（`1m` / `1h` / `1d`）与异常流量检测（单分钟阈值、7 天基线突增、息屏后台异常流量）。
- **极简原生桌面端（`desktop/`，Tauri v2 + React + ECharts）**：
  - 一级监控主视图聚焦 **真实 VPN 套餐消耗 KPI（含迷你趋势折线）**、双色趋势图与可双向交叉下钻的软件/域名排行表，支持一键导出 UTF-8 CSV 报表。
  - 二级侧滑抽屉与分组弹窗收纳守护进程实时指标、运行日志、异常流量告警中心（含系统原生通知）、告警白名单与阈值配置。
  - **macOS 原生 Touch ID 指纹授权**：基于 `LocalAuthentication.framework` 与受控助手脚本，一次性配置后启停后台采集直接按指纹验证。
  - **可配置菜单栏托盘**：支持后台驻留、开机自启，以及菜单栏右键直切 7 种显示模式（VPN 套餐、总流量、套餐+总计、实时网速 `↓/↑`、Top 消耗应用、直连流量、仅图标）。

## 目录结构

```text
traffic-monitor/
├── daemon/                  # Rust 后台采集守护进程与 SQLite 时序存储引擎
├── desktop/                 # Tauri v2 + React 18 + ECharts 桌面客户端
├── docs/                    # 架构设计与实施方案文档
└── scripts/                 # macOS 独立 .app / .dmg 一键打包脚本
```

## 快速开始（macOS）

### 1. 编译守护进程

```bash
cd daemon
cargo test
cargo build --release
```

### 2. 启动桌面端开发模式

```bash
cd desktop
npm install
npm run tauri dev
```

打开窗口后点击左上角 **开始采集**（可在「引擎与数据」抽屉中启用 Touch ID 指纹验证），守护进程默认将实时数据写入 `~/.traffic-monitor/traffic.db`。

### 3. 一键打包独立 `.app` 与 `.dmg`

```bash
./scripts/package-macos.sh
```

打包产物自动内嵌 `traffic-monitor-daemon`，输出至 `desktop/src-tauri/target/release/bundle/`。
