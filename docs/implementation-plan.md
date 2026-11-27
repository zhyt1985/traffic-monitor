# Traffic Monitor 跨平台网络流量监控软件实施方案

> 本文档基于需求分析与 macOS 端命令行技术验证（PoC）真机实测结果编写，作为项目正式进入研发阶段的架构设计与实施基准。

## 1. 项目背景与核心目标

开发一款运行于 **macOS** 与 **Windows** 的跨平台桌面网络流量监控软件，解决现有工具在开启 VPN、TUN 虚拟网卡或本地代理后无法准确归因的痛点，实现：

- **四维细粒度归因**：穿透 VPN 代理与虚拟网卡黑盒，精准呈现「软件（应用）→ 进程（PID）→ 域名 / IP → 网卡 / 代理链路」四层流量消耗。
- **任意时间范围查询与下钻**：支持快捷预设与自定义起止时间查询、趋势图区间刷选及「软件 ↔ 进程 ↔ 域名」双向交叉下钻。
- **异常流量及时发现与告警**：通过规则阈值、历史基线突增及息屏静默检测，第一时间定位后台偷跑流量或异常外连。

---

## 2. 技术验证（PoC）实测结论与关键输入

在正式开发前，已在 `poc-macos/` 目录完成基于 macOS 原生 `libpcap (pktap)` + `libproc` 的命令行验证原型，并在 **macOS 26.7.1 (arm64) + Clash Verge (`verge-mihomo`) TUN + Fake-IP** 真实环境下完成两轮实测（`report.csv` 与 `detail.csv`），得出以下决定性结论：

1. **核心采集路线可行**：`pktap,all` 成功同时捕获物理网卡（`en0`）、VPN 虚拟网卡（`utun6`）与回环（`lo0`），精准识别 23 个具体应用与进程（含 `.app` 聚合），未归因流量 `<kernel/unknown>` 占比不足 **0.04%**；新建连接在 `utun6` Fake-IP（`198.18.0.0/15`）下可准确还原真实域名（如 `skydrive.wns.windows.com`、`docs.qq.com`、`registry.npmjs.org`、`galileotelemetry.tencent.com`）。
2. **暴露出「代理三段镜像」导致的流量放大问题**：实测 `OneDrive.app` 实际下载 66.46 MB，而代理核心 `verge-mihomo` 同步记录了 71.12 MB 下行 + 68.17 MB 上行（共 139.29 MB），同一份流量在「业务进程 ↔ 代理本地镜像 ↔ 代理物理出站」被重复统计约 **3 倍**。正式版必须内置代理进程识别与双视角去重模型。
3. **暴露出回环地址 `127.0.0.1` 域名缓存串号 Bug**：将回环连接提取的 TLS SNI 写入全局 `IP → 域名` 缓存会导致不同软件发往 `127.0.0.1` 的代理流量互相覆盖域名。正式版严禁回环地址写入全局 IP 缓存，必须仅按精确五元组独立绑定。
4. **验证了守护进程开机常驻的必要性**：早于采集工具启动的存量长连接（如 `OneDrive.app` 存量下载与部分 `198.18.0.x` 连接）因未经过启动后的 DNS/TLS 握手，无法直接从载荷还原域名。后台守护进程开机自启可覆盖绝大多数连接生命周期。

---

## 3. 总体架构设计

采用**「特权后台守护进程（Daemon / Service）+ 普通用户态桌面 UI」**前后端分离架构：高权限网络采集收敛在无界面守护进程中随系统自启，桌面 UI 以普通用户权限运行，关闭窗口不中断流量记录。

```mermaid
flowchart LR
    subgraph Collect["平台采集适配层"]
        MAC["macOS: libpcap pktap + libproc"]
        WIN["Windows: ETW Kernel-Network + WinDivert/Npcap"]
    end

    subgraph Core["后台守护进程 (Rust Daemon / Service)"]
        ATTR["归因与去重引擎\n(.app 聚合 / 代理双视角去重)"]
        PARSE["多协议域名解析器\n(DNS / Fake-IP / SNI / QUIC / SOCKS5)"]
        STORE[("SQLite WAL 时序库\n(1m / 1h / 1d 三层降采样)")]
        ALERT["异常检测与告警引擎\n(阈值 / 基线突增 / 息屏监控)"]
    end

    subgraph Desktop["桌面客户端 (Tauri v2)"]
        UI["主界面可视化\n(时间范围查询 / 趋势刷选 / 交叉下钻)"]
        TRAY["菜单栏 / 系统托盘\n(实时网速 / 原生告警通知)"]
    end

    Collect --> PARSE
    Collect --> ATTR
    PARSE --> ATTR
    ATTR --> STORE
    ATTR --> ALERT
    STORE <-->|"Unix Socket / Named Pipe"| UI
    ALERT -->|"推送告警事件"| TRAY
    UI --- TRAY
```

---

## 4. 技术栈选型

| 层级 | 推荐选型 | 选型理由 |
| :--- | :--- | :--- |
| **后台采集与核心引擎** | **Rust**（底层通过 FFI 封装系统 C/Win32 API） | 零 GC 停顿，高吞吐下 CPU/内存开销极低；编译为单一静态二进制，便于部署为 macOS LaunchDaemon 与 Windows Service |
| **桌面端框架与前端** | **Tauri v2 + React + TypeScript + ECharts** | 内存占用远低于 Electron，安装包小，原生支持 macOS Menu Bar 与 Windows System Tray |
| **本地时序存储** | **SQLite（WAL 模式）** | 零运维单文件本地存储，配合内存批量聚合与复合索引，可稳定支撑千万级分钟明细与毫秒级范围查询 |
| **进程间通信（IPC）** | Unix Domain Socket（macOS）/ Named Pipe（Windows） | 仅本机可访问，不暴露网络端口；支持实时速率流式推送与历史范围 RPC 查询 |

---

## 5. 核心模块详细设计

### 5.1 双平台统一采集适配层

定义统一的内部事件结构 `PacketEvent`，向上屏蔽操作系统差异：

- 字段：`ts`、`pid`、`epid`、`proc_name`、`app_name`、`iface`、`iface_kind (PHYS | VPN | LOOP | OTHER)`、`dir (IN | OUT)`、`wire_len`、`five_tuple`、`payload_slice`。
- **macOS 适配器**：基于已验证的 `libpcap (pktap,all)` + `libproc`，兼容 XNU `pktap_header` v1/v2；监听系统网络配置变更与休眠唤醒事件自动重连。未来若需上架 Mac App Store 或增加防火墙断网能力，可平滑替换为 `NEFilterDataProvider`。
- **Windows 适配器**：第一阶段采用 **ETW（`Microsoft-Windows-Kernel-Network`）+ WinDivert / Npcap** 旁路解析，免去自研 WFP 内核驱动的 EV 代码签名与 WHQL 认证门槛；ETW 负责内核级进程 PID 与收发字节统计（覆盖物理网卡、`Wintun`/TAP 与回环），旁路解析负责提取 DNS/SNI/HTTP/SOCKS5 域名。后续商业版可按需演进为签名版 WFP Callout 驱动。

### 5.2 代理去重与双视角统计模型

针对 PoC 发现的 `verge-mihomo` 三段镜像重复统计问题，建立双视角统计与分网卡计量机制：

- **代理核心识别**：内置常见代理内核特征库（`verge-mihomo`、`clash`、`sing-box`、`v2ray`、`xray`、`surge` 等）并允许用户自定义；辅以行为识别（监听本地代理端口或持有 TUN 句柄且在物理网卡高频出站）。
- **应用 / 域名消耗视角（默认主视图）**：统计所有**非代理业务进程**在 `PHYS`（直连）、`VPN/TUN`（虚拟网卡）和 `LOOP`（指向代理端口）上的流量，自动剔除代理内核在 `utun`/`lo0` 上的镜像转发流量及代为转发的出站流量，避免 3 倍放大。
- **物理宽带总盘视角（对账视图）**：独立累计物理网卡（`en*` / Ethernet / Wi-Fi）真实外网收发字节，用于与运营商账单核对，并量化展示代理隧道封装开销占比（如 PoC 实测约 5% 封装增量）。
- **分网卡维度聚合**：按应用/域名聚合时不再覆盖为单一 `iface_type` 标签，而是拆分记录 `phys_bytes`、`vpn_bytes`、`loop_bytes` 三项独立指标。

### 5.3 多协议域名还原引擎

- **回环隔离铁律**：严禁将 `127.0.0.0/8`、`::1` 及本地代理网关 IP 写入全局 `IP → 域名` 缓存；所有回环代理连接仅通过**精确五元组（`flow_cache`）**独立绑定域名，根治跨进程串号。
- **多协议载荷解析**：
  - **DNS 响应（UDP/TCP 53）**：解析 A/AAAA/CNAME，自动标记 `198.18.0.0/15` Fake-IP 网段。
  - **TLS ClientHello SNI**：覆盖任意 TCP 端口的 HTTPS 握手。
  - **HTTP `Host` 与代理 `CONNECT`**：直接提取明文 HTTP 及本地 HTTP 代理目标域名。
  - **SOCKS5 握手（新增）**：解析 `ATYP=0x03` 域名字段。
  - **QUIC / HTTP3 Initial 包（新增）**：解密 Initial 帧提取 TLS ClientHello SNI，覆盖现代浏览器 HTTP/3 流量。
- **盲区透明降级**：遇到纯 IP 直连或 DoH + ECH 加密隐藏域名时，降级展示目标 IP 与离线 GeoIP / ASN 归属，并在界面标注「加密隐藏 / 仅 IP 可见」。

### 5.4 本地 SQLite 时序存储与查询设计

采用「内存按秒聚合 → 每 5 秒单事务批量写入 SQLite WAL」策略，避免逐包写盘；通过三层降采样表平衡精度与磁盘占用：

```sql
-- 1. 应用维度字典表
CREATE TABLE IF NOT EXISTS apps (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    app_name    TEXT NOT NULL UNIQUE,   -- 如 Google Chrome.app / OneDrive.app
    bundle_id   TEXT,
    exec_path   TEXT,
    is_proxy    INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL
);

-- 2. 分钟级明细表（默认保留 7 天，支撑精细时段趋势与刷选）
CREATE TABLE IF NOT EXISTS traffic_1m (
    ts_min      INTEGER NOT NULL,       -- 分钟级 Unix 时间戳（对齐 60s）
    app_id      INTEGER NOT NULL,
    proc_name   TEXT NOT NULL,
    domain      TEXT NOT NULL,          -- 域名或降级 IP
    iface_kind  INTEGER NOT NULL,       -- 0:PHYS, 1:VPN, 2:LOOP, 3:OTHER
    is_fake_ip  INTEGER NOT NULL DEFAULT 0,
    rx_bytes    INTEGER NOT NULL DEFAULT 0,
    tx_bytes    INTEGER NOT NULL DEFAULT 0,
    pkts        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ts_min, app_id, proc_name, domain, iface_kind)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_t1m_ts_app    ON traffic_1m (ts_min, app_id);
CREATE INDEX IF NOT EXISTS idx_t1m_ts_domain ON traffic_1m (ts_min, domain);

-- 3. 小时级聚合表（默认保留 90 天）与天级聚合表（默认保留 365 天）
CREATE TABLE IF NOT EXISTS traffic_1h (
    ts_hour     INTEGER NOT NULL,
    app_id      INTEGER NOT NULL,
    domain      TEXT NOT NULL,
    iface_kind  INTEGER NOT NULL,
    rx_bytes    INTEGER NOT NULL DEFAULT 0,
    tx_bytes    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ts_hour, app_id, domain, iface_kind)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS traffic_1d (
    ts_day      INTEGER NOT NULL,
    app_id      INTEGER NOT NULL,
    domain      TEXT NOT NULL,
    iface_kind  INTEGER NOT NULL,
    rx_bytes    INTEGER NOT NULL DEFAULT 0,
    tx_bytes    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ts_day, app_id, domain, iface_kind)
) WITHOUT ROWID;

-- 4. 异常告警事件表
CREATE TABLE IF NOT EXISTS alert_events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    triggered_at INTEGER NOT NULL,
    rule_type   TEXT NOT NULL,          -- threshold | spike | idle_bg | new_proc
    app_id      INTEGER,
    domain      TEXT,
    metric_val  INTEGER NOT NULL,
    detail_json TEXT,
    acked       INTEGER NOT NULL DEFAULT 0
);
```

- **查询自动路由**：时间跨度 ≤ 48 小时查 `traffic_1m`；48 小时～30 天查 `traffic_1h`；> 30 天查 `traffic_1d`，确保任意时间范围查询响应在 50ms 内。
- **自动清理**：后台定时执行降采样归并、过期数据清理与增量 `PRAGMA incremental_vacuum`，并支持用户设置磁盘上限。

### 5.5 异常流量检测与告警引擎

- **静态阈值规则**：支持整机、单应用、单域名维度的滑动窗口速率告警（如连续 3 分钟上传超 5 MB/s）与周期配额告警（如单日超 10 GB）。
- **动态基线突增**：基于近 7 天同时段滑动均值与标准差识别异常尖峰。
- **息屏 / 空闲后台检测**：监听系统锁屏与用户无操作状态，针对非白名单进程在空闲期间的持续高消耗触发告警。
- **告警闭环与降噪**：支持白名单（如云盘同步、系统更新）与冷却静默时间；触发系统原生通知并高亮托盘/菜单栏图标，点击直达对应异常时间段与进程/域名下钻详情页。

---

## 6. 分阶段实施计划与验收标准（8～10 周）

| 阶段 | 周期 | 核心交付物 | 验收标准 |
| :--- | :--- | :--- | :--- |
| **Phase 1：采集引擎完善与双端验证** | 第 1～2 周 | 修复 `poc-macos` 的 `127.0.0.1` 串号并增加代理双视角去重；补齐 SOCKS5 与 QUIC SNI 解析；搭建 Windows ETW + WinDivert PoC | 双平台开启代理/TUN 后无 3 倍重复统计；新建连接域名还原率 > 95%；业务视角与物理总盘差值符合封装开销预期 |
| **Phase 2：守护进程与本地存储** | 第 3～4 周 | Rust 跨平台 Daemon 主体、统一采集 Trait、SQLite 三层降采样与查询路由、UDS/Named Pipe IPC、开机自启与休眠自动恢复 | 后台连续运行 24 小时无内存泄漏；千兆满速下载时 CPU < 3%、内存 < 100 MB、丢包率 < 0.5% |
| **Phase 3：桌面端 UI 与多维下钻** | 第 5～7 周 | Tauri v2 主界面、菜单栏/托盘实时网速、时间范围选择器、趋势图区间刷选、软件/进程/域名双向交叉下钻、双视角切换与 CSV/JSON 导出 | 任意 7 天/30 天范围查询响应 < 100ms，图表刷选与明细排行联动流畅 |
| **Phase 4：异常告警与打包发布** | 第 8～10 周 | 阈值/基线/息屏告警引擎、白名单与通知跳转、macOS Developer ID 签名公证（DMG/PKG）、Windows 安装包签名（MSI/NSIS） | 通过全新系统安装、权限引导、休眠唤醒、网卡切换及 5 类代理场景回归测试 |

---

## 7. 关键风险与应对预案

1. **Windows 安全软件误报与驱动受限**：WinDivert / Npcap 在部分安全软件下可能触发拦截提示。应对方案：使用正规代码签名证书签发安装包并提供清晰组件说明；在受限企业环境下提供纯 ETW 降级模式（仍可完整统计进程与 IP 流量）。
2. **macOS 系统升级与后台权限引导**：`pktap` 需要 `root` 权限的 LaunchDaemon。应对方案：通过标准 PKG / `SMAppService`（macOS 13+）提供可视化引导，并在 CI 中持续验证新版本 macOS 的 `pktap` 结构体兼容性。
3. **DoH + ECH 加密域名盲区**：应用同时启用 DoH 与 TLS ECH 时无法旁路明文读取域名。应对方案：在 UI 层明确标识加密隐藏状态并补充 GeoIP / ASN 归属，避免用户误判为漏报。
