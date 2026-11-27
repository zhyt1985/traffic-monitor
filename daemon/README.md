# Traffic Monitor Daemon (Phase 2 — Rust)

跨平台（macOS & Windows）后台网络流量采集守护进程与 SQLite 三层时序存储引擎。

## 目录结构

- `sql/schema.sql`：SQLite WAL 三层降采样建表 DDL（`traffic_1m` / `traffic_1h` / `traffic_1d` / `traffic_wire_1m` / `apps` / `alert_events`）
- `src/model.rs`：跨平台统一事件与查询返回模型（`PacketEvent`、`TimeRangeQuery`、`QueryResponse`）
- `src/capture/`：双平台统一采集 Trait（`PacketCapture`）及 `macos.rs`（`libpcap pktap + libproc`）、`windows.rs`（ETW + WinDivert/Npcap 适配器骨架）
- `src/engine/`：纯 Rust 协议解析器（DNS/Fake-IP/TLS SNI/HTTP/SOCKS5/回环守卫）与代理双视角去重聚合器（支持 `--proxy-port` 排除本机应用内部 IPC 回环）
- `src/storage/sqlite.rs`：批量事务 `flush_buckets()`、三层降采样与过期清理 `run_rollup_and_retention()`、自动路由时间范围查询 `query_traffic()`

## 构建与运行

若本机尚未安装 Rust 工具链，请先执行：

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

进入 `daemon` 目录运行单元测试与编译：

```bash
cd daemon
cargo test
cargo build --release
```

常用子命令：

```bash
# 1. 启动采集守护进程（每 5 秒批量写入 SQLite，默认开启代理去重）
sudo ./target/release/traffic-monitor-daemon run --db ./traffic.db --iface pktap,all --flush-sec 5

# 2. 按时间范围查询统计结果（自动按跨度路由至 1m / 1h / 1d 表，输出 JSON）
./target/release/traffic-monitor-daemon query --db ./traffic.db --from 1760000000 --to 1760086400 --group app

# 3. 手动触发一次三层降采样与过期清理
./target/release/traffic-monitor-daemon rollup --db ./traffic.db
```
