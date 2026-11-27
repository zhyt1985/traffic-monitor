<div align="center">

# Traffic Monitor

**跨平台本机网络流量监控桌面软件 — 穿透 VPN 代理，精准看清每个软件真实消耗的 VPN 套餐流量**

`Platform: macOS | Windows` · `Daemon: Rust` · `Desktop: Tauri v2 + React` · `Storage: SQLite WAL` · `License: MIT`

[核心痛点](#为什么做-traffic-monitor) · [核心特性](#核心特性) · [系统架构](#系统架构) · [界面预览](#界面预览) · [快速开始](#快速开始) · [打包发布](#打包与发布) · [隐私与安全](#隐私与安全)

</div>

## 为什么做 Traffic Monitor？

开启 Clash Verge / Mihomo 等代理工具（TUN 虚拟网卡或系统代理模式）后，传统流量监控软件往往会失真。**Traffic Monitor** 专为代理与多网卡环境设计：

| 传统监控痛点 | Traffic Monitor 的解决方案 |
| :--- | :--- |
| **所有流量被代理进程吞掉**，只看到代理内核耗了 10 GB，不知道是哪个软件干的 | 基于内核 `pktap` + `libproc` 穿透 TUN / `lo0`，精准归因到真实应用（`.app`）与进程（PID），并做代理镜像双视角去重 |
| **Fake-IP（`198.18.0.0/15`）或本地回环代理（`lo0`）看不到真实域名** | 多源协议还原（DNS / TLS SNI / HTTP / SOCKS5）+ Mihomo 连接元数据回填，彻底消除 `<local-proxy>` 盲区 |
| **分不清哪些流量扣了付费 VPN 套餐，哪些走了 `DIRECT` 直连** | 自动直连 Clash Verge 内置控制 Socket（无需手动开外部控制端口），实时按路由链拆分 **`VPN 套餐 (Proxy)`** 与 **`直连 (DIRECT)`** |
| **后台云盘/软件偷偷跑光月度流量，事后才发现** | 内置单分钟阈值、7 天基线突增与息屏后台异常检测，推送系统原生通知并支持一键定位 ±15 分钟明细 |

## 核心特性

### 1. 内核级全链路采集（`daemon/`）
- **多网卡同步捕获**：macOS 通过原生 `libpcap (pktap,all)` 一次监听物理网卡（`en*`）、VPN 虚拟网卡（`utun*`）与本地代理回环（`lo0`）。
- **双视角去重对账**：自动剥离 `verge-mihomo` / `clash` / `sing-box` 等代理内核的重复转发流量，同时保留物理网卡外网总盘用于核对。
- **Clash Verge (Mihomo) 开箱直连**：默认自动探测本机 Mihomo Unix Socket（同时兼容 TCP 控制器端口与 Secret），零配置区分付费节点与直连流量。
- **三层时序降采样**：基于 SQLite WAL 模式自动维护 `traffic_1m`（7 天）→ `traffic_1h`（90 天）→ `traffic_1d`（长期），桌面端只读并发查询零阻塞。

### 2. 极简原生桌面体验（`desktop/`）
- **一级 / 二级清晰分层**：
  - **一级主视图**：聚焦「真实 VPN 套餐消耗」高亮 KPI（含 SVG 迷你趋势折线）、双色渐变趋势图、应用/域名双向交叉下钻排行表与一键导出 UTF-8 CSV 报表。
  - **二级侧滑抽屉 & 分组设置**：将守护进程指标（PID/CPU/内存/库体积）、实时日志、数据源切换、告警中心及三标签页偏好设置（告警策略 / 代理与 Mihomo / 桌面与菜单栏）按需收纳，不干扰主屏。
- **macOS 原生 Touch ID 指纹启停**：基于 `LocalAuthentication.framework`，一次性授权后启停后台采集直接按指纹验证，告别反复输密码。
- **可配置菜单栏托盘**：支持关闭窗口最小化后台驻留、开机自启，以及右键菜单直切 **7 种显示模式**（VPN 套餐消耗、应用总流量、套餐+总计、实时网速 `↓/↑`、Top 消耗应用、直连流量、仅图标）与独立统计周期（今日累计 / 1h / 15m / 跟随主窗）。

## 系统架构

![Traffic Monitor 系统架构图](docs/images/architecture.svg)

更详细的双平台技术方案、数据库 Schema 与协议解析设计见 [docs/implementation-plan.md](docs/implementation-plan.md)。

## 界面预览

| 一级核心监控主视图 | 二级运维抽屉 & 偏好设置 | 顶部菜单栏右键直切 & 告警中心 |
| :---: | :---: | :---: |
| ![一级主视图](docs/images/dashboard.svg) | ![二级抽屉与设置](docs/images/drawer-settings.svg) | ![菜单栏与告警](docs/images/menubar-alerts.svg) |
| 真实 VPN 套餐 KPI、迷你趋势线、双色面积图与软件排行 | 守护进程指标、Touch ID 开关、实时日志与三标签页设置 | 7 种菜单栏显示模式右键直切与异常流量侧滑抽屉 |

## 快速开始

### 环境要求（macOS）
- macOS 13+（Apple Silicon / Intel）
- Rust 工具链（`rustup` 最新 stable）
- Node.js 20+ 与 `npm`
- Xcode Command Line Tools（提供 `clang` 与系统 `libpcap` / `LocalAuthentication`）

### 1. 编译后台守护进程

```bash
cd daemon
cargo test
cargo build --release
```

### 2. 启动桌面客户端（开发模式）

```bash
cd desktop
npm install
npm run tauri dev
```

启动后：
1. 点击左上角 **开始采集**（首次需管理员授权以开启 `pktap` 抓包，数据默认写入 `~/.traffic-monitor/traffic.db`）。
2. 打开右上角 **引擎与数据** 抽屉，可一键启用 **Touch ID 指纹授权**，后续启停采集直接按指纹即可。
3. 若本机运行了 Clash Verge，守护进程会自动连接内置控制器 Socket（可在运行日志中看到 `mihomo=CONNECTED`）。

### 3. 命令行独立运行（可选）

```bash
# 启动后台采集（每 5 秒刷盘，单应用阈值 50 MB/分，息屏阈值 10 MB/分）
sudo ./daemon/target/release/traffic-monitor-daemon run \
  --db ~/.traffic-monitor/traffic.db \
  --iface pktap,all \
  --flush-sec 5 \
  --app-threshold-mb 50 \
  --idle-threshold-mb 10

# 查询近 1 小时按软件聚合的 JSON 统计（仅看 VPN 套餐流量）
./daemon/target/release/traffic-monitor-daemon query \
  --db ~/.traffic-monitor/traffic.db \
  --from $(($(date +%s) - 3600)) \
  --to $(date +%s) \
  --group app \
  --only-proxy
```

## 打包与发布

项目内置一键打包脚本，会自动编译 Release 版 `daemon` 并内嵌至 `.app/Contents/Resources/`，生成独立的 macOS `.app` 与 `.dmg` 安装包：

```bash
./scripts/package-macos.sh
```

打包完成后产物位于：
- `desktop/src-tauri/target/release/bundle/macos/Traffic Monitor.app`
- `desktop/src-tauri/target/release/bundle/dmg/Traffic Monitor_*.dmg`

> 若从开发版切换到正式 `.app` 路径，打开「引擎与数据」抽屉重新开启一次 Touch ID 即可更新授权绑定路径。

## 项目结构

```text
traffic-monitor/
├── daemon/                         # Rust 后台采集守护进程
│   ├── sql/schema.sql              # SQLite WAL 三层表与告警表 DDL
│   └── src/
│       ├── capture/                # macOS pktap+libproc / Windows ETW 采集层
│       ├── engine/                 # 协议解析、代理去重、Mihomo API、异常检测
│       └── storage/                # SQLite 批量落盘、降采样与时间范围查询
├── desktop/                        # Tauri v2 + React 18 + ECharts 桌面端
│   ├── src/                        # 一级主视图、二级抽屉、设置弹窗、Sparkline
│   └── src-tauri/                  # Tauri 后端、托盘子菜单、Touch ID 桥接、设置持久化
├── docs/                           # 架构文档与展示图
│   ├── implementation-plan.md      # 跨平台详细实施方案
│   └── images/                     # 架构图与界面截图
└── scripts/
    └── package-macos.sh            # macOS .app / .dmg 一键打包脚本
```

## 隐私与安全

- **100% 本地运行，零数据上传**：所有抓包统计、域名记录与告警事件仅保存在本机 `~/.traffic-monitor/traffic.db` 与 `settings.json`，无任何遥测或远程上报。
- **最小权限边界**：桌面 UI 进程以普通用户只读模式查询 SQLite；Touch ID 授权仅允许启停当前项目守护进程，不开放任意命令权限。
- **严格隔离本地数据**：`.gitignore` 默认忽略所有 `*.db`、`*.csv`、`*.pcap`、`settings.json` 与代理订阅配置文件，防止个人上网记录误提交。

## 路线图 (Roadmap)

- [x] **Phase 1–2**：macOS `pktap + libproc` 内核采集、Fake-IP/SNI 域名还原、代理双视角去重与 SQLite WAL 三层存储
- [x] **Phase 3**：Tauri v2 + React + ECharts 桌面端、时间范围路由查询与软件/域名双向交叉下钻
- [x] **Phase 4**：阈值 / 7 天基线突增 / 息屏后台异常检测、告警中心与系统原生通知
- [x] **Phase 5**：Clash Verge (Mihomo) Unix Socket 直连识别真实 VPN 套餐流量、Touch ID 指纹启停、一级/二级界面重构、7 种模式可配置菜单栏托盘、CSV 导出与 macOS `.dmg` 一键打包
- [ ] **Phase 6**：Windows 端 ETW + WinDivert 采集实现与 Windows 服务化
- [ ] **Phase 7**：排行表直接展示命中的具体代理节点名称与分流规则，扩展支持 Surge / Sing-box 控制器

## License

MIT License
