# EasyTier 控制台（easytier-admin）

[简体中文](./README.md) | [English](./README.en.md)

基于官方 [EasyTier](https://easytier.cn/guide/introduction.html) 的 **`easytier-core` / `easytier-cli`** 构建的可视化网络与节点管理控制台。

- **前端**：Vue 3 + Vite + TypeScript + Naive UI + Pinia + Vue Router + Vue Flow + ECharts
- **后端**：Rust + Axum + tokio + rusqlite（SQLite，bundled）+ AES-256-GCM/Argon2id
- **节点能力**：由 `easytier-core` 提供，控制台通过 `easytier-cli` 的 RPC 门户（`-p 127.0.0.1:<rpc-port>`）读取节点/路由/凭据/统计信息

> 控制台在宿主机上托管网络的 **共享节点（relay / 管理节点）**，并为客户端节点 **签发临时凭据**，客户端凭据接入指定网络，无需分发网络主密钥。

---

## 界面预览

| 概览 | 网络管理 |
| --- | --- |
| ![概览](./docs/screenshots/dashboard.png) | ![网络管理](./docs/screenshots/networks.png) |

---

## 功能特性

| 模块 | 说明 |
| --- | --- |
| 管理员与账号 | 首次运行初始化管理员；Argon2id 强哈希；强密码策略；多用户与角色（管理员/运维/访客）；修改/重置密码 |
| 账号安全 | TOTP 动态验证码（扫码绑定、登录二次验证、管理员可强制/重置）、登录失败锁定、鉴权失败日志对接 fail2ban |
| 网络管理 | 新建/编辑/删除网络（共享节点实例），启停/重启，自动启动，自动分配监听端口与 RPC 端口，安全模式、`network_secret`（KDF 派生）与固定公钥 |
| 节点管理 | 新建**固定节点**（`network_secret` 接入，不签发凭据）或**临时节点**（签发凭据）；自动分配虚拟 IP；节点在线状态、延迟、流量、NAT 类型；一键接入命令 / `config.toml` / 二维码 |
| 连接拓扑 | 基于实时 peer 数据渲染节点连接图（Vue Flow），区分直连/中继、在线/离线 |
| 凭据管理 | 通过 `easytier-cli credential` 签发/列举/撤销临时凭据，支持 TTL、ACL 分组、是否允许中继、允许代理网段、是否可复用 |
| 多用户与分享 | 网络归属于创建者；非管理员仅能看到自己创建或被分享的网络（管理员可见全部）；可将网络以「只读 / 可管理」分享给其他用户；支持归属转移 |
| 日志中心 | 控制台操作审计日志；`easytier-core` 运行日志实时 SSE 推送 + 历史落库检索 |
| 仪表盘 | 网络/节点/凭据统计，全局流量曲线（每 30s 采样），最近操作与错误日志 |
| 系统设置 | `easytier-core`/`easytier-cli` 路径、默认公共共享节点、端口范围、日志储存期限；二进制可用性检测 |

---

## 架构

```
┌──────────────────────────────────────────────────────────────┐
│                        浏览器 / Web 前端                        │
│   Vue3 + Naive UI + Vue Flow + ECharts （同容器内由后端托管）    │
└───────────────▲──────────────────────────────┬───────────────┘
                │ REST / SSE（httpOnly Cookie）  │
┌───────────────┴──────────────────────────────▼───────────────┐
│                      Rust 后端（Axum + tokio）                  │
│  鉴权 · 网络/节点/凭据服务 · 进程管理 · 日志采集 · 审计          │
│  SQLite(rusqlite)  ·  AES-256-GCM 加密敏感字段                 │
└───────┬───────────────────────────────┬──────────────────────┘
        │ 子进程托管                     │ RPC（JSON）
        ▼                               ▼
  easytier-core  ── 共享节点 ─────►  easytier-cli -p 127.0.0.1:<port> -o json
        │
        │ NAT 穿透 / 中继
        ▼
  客户端节点（凭据接入，--secure-mode --credential）
```

后端与每个网络的共享节点一一对应：

1. 控制台根据网络配置生成 TOML 配置文件；
2. 以子进程方式执行 `easytier-core -c <config.toml>`，该实例作为网络的共享节点 / 管理节点；
3. 通过 `easytier-cli` 与该实例的 RPC 门户通信，读取 peer、route、node、credential、stats；
4. 客户端节点使用控制台签发的凭据接入网络。

---

## 快速开始

### 前置条件

- Node.js ≥ 20（开发推荐 22+）
- Rust ≥ 1.75（含 cargo，用于编译后端）
- pnpm ≥ 10
- 已安装 `easytier-core` 与 `easytier-cli`（可从 [EasyTier Releases](https://github.com/EasyTier/EasyTier/releases) 下载），并在 `PATH` 中，或通过 `EASYTIER_CORE_PATH` / `EASYTIER_CLI_PATH` 指定绝对路径
- Linux 下需要 `NET_ADMIN` 权限与 `/dev/net/tun`（创建 TUN 设备）

### 1. 本地开发

```bash
cp .env.example .env          # 按需修改端口、二进制路径等
pnpm install
pnpm dev                      # 同时启动后端(:11211) 与前端(:5173)
```

前端开发服务器已将 `/api` 代理到后端，访问 http://localhost:5173 即可。

### 2. 生产构建（单进程托管前后端）

```bash
pnpm install
pnpm build                    # 构建前端 dist + 编译 Rust 后端（release）
pnpm start                    # 运行 Rust 后端并托管前端静态资源
# 访问 http://<host>:11211
```

### 3. Docker 部署

```bash
# 建议固定 APP_SECRET（用于 JWT 与敏感字段加密）
# 可执行：openssl rand -base64 48
# 然后写入项目根目录的 .env 文件（docker compose 会自动读取）
docker compose up -d --build
# 默认访问 http://<host>:11211
```

镜像说明：

- 多阶段构建：`rust:1-slim` 编译后端为**自包含单文件二进制**（rusqlite bundled，内联 HTTP/SQLite/加密等依赖），`node:24-slim` 编译前端；运行时基于 `debian:bookworm-slim`，**不再需要 Node.js**；
- 通过 `EASYTIER_IMAGE`（默认 `easytier/easytier:latest`）复制**静态链接**的 `easytier-core` / `easytier-cli`，无需从 GitHub 下载，也无需在容器内编译原生模块；
- 依赖走国内源：npm → `registry.npmmirror.com`，crates → `rsproxy.cn`，Docker 基础镜像 → DaoCloud。

网络模式：

- 默认使用 bridge + 端口映射，可通过 `http://localhost:<WEB_PORT>` 访问（`WEB_PORT` 默认 `11211`，在 `.env` 中可调整）；
- EasyTier 监听端口默认映射 `11011-11029`（tcp/udp）。如宿主端口被占用，可调整 `.env` 中的 `EASYTIER_LISTEN_PORT_START` 与 compose 中的端口范围；
- **在 Linux 宿主机生产部署时**，为获得最佳 NAT 穿透 / P2P 效果，建议将 `docker-compose.yml` 改为 `network_mode: host`（并移除 `ports` 段），此时共享节点直接使用宿主机端口。

> 也可挂载宿主机的 EasyTier 二进制（需与本机架构匹配）：
> `-v /usr/local/bin/easytier-core:/usr/local/bin/easytier-core:ro`，并保持 `EASYTIER_CORE_PATH` 不变。

---

## 首次使用流程

1. 打开控制台，进入**初始化页面**创建管理员账号（密码需 ≥12 位且包含大小写、数字、特殊字符）。
2. 「网络管理」→ **新建网络**：填写网络名称、EasyTier 网络标识（`network-name`）、虚拟网段（如 `10.126.126.1/24`）、公共共享节点；**开启安全模式时必须设置网络密钥（`network_secret`）**，输入的密钥会经 Argon2id 强加密转换（KDF 派生）后使用，明文不落库；并选择是否立即启动。
   - 启动后，该网络即由控制台托管的 `easytier-core` 共享节点运行。
3. 「节点管理」→ **新建节点**：选择网络与**节点类型**——**固定节点**（用 `network_secret` 接入，不签发凭据）或**临时节点**（签发凭据）；系统自动分配虚拟 IP。
4. 在节点列表中点击 **接入**：获取一键运行命令、`config.toml` 与二维码，在目标设备上执行即可通过凭据加入网络。
5. 在网络详情中查看**节点详情 / 活跃情况 / 连接拓扑 / 路由表 / 凭据 / 运行日志**。

客户端接入分两种（对应官方场景一与场景三）：

**固定节点**（`network_secret` 接入，无需 `--credential`）：

```bash
easytier-core -d \
  --network-name <网络标识> \
  --network-secret '<KDF 派生后的网络密钥>' \
  --secure-mode \
  --local-private-key '<本节点私钥-base64>' \
  --local-public-key '<本节点公钥-base64>' \
  -p tcp://<共享节点地址>:11011
```

控制台生成的 `config.toml` 已含 `network_secret` 与安全模式，直接启动即可：

```toml
instance_name = "office-node-1"
hostname = "node-1"
ipv4 = "10.126.126.2"
listeners = ["tcp://0.0.0.0:11010", "udp://0.0.0.0:11010"]

[network_identity]
network_name = "office"
network_secret = "<KDF 派生后的网络密钥>"

[secure_mode]
enabled = true
local_private_key = "<本节点私钥-base64>"
local_public_key = "<本节点公钥-base64>"

[[peer]]
uri = "tcp://shared-node.example.com:11011"
peer_public_key = "<共享节点公钥-base64>"
```

```bash
easytier-core -c config.toml
```

**临时节点**（凭据接入，`--credential` 隐式开启安全模式，无需 `network_secret`）：

```bash
easytier-core -d \
  --network-name <网络标识> \
  --secure-mode \
  --credential <凭据密钥> \
  -p tcp://<共享节点或公共节点地址>:11010
```

控制台生成的 `config.toml` 不含 `network_secret`，需在命令行补充凭据：

```toml
instance_name = "office-node-1"
hostname = "node-1"
ipv4 = "10.126.126.2"
listeners = ["tcp://0.0.0.0:11010", "udp://0.0.0.0:11010"]

[network_identity]
network_name = "office"

[secure_mode]
enabled = true

[[peer]]
uri = "tcp://shared-node.example.com:11010"
peer_public_key = "<共享节点公钥-base64>"
```

```bash
easytier-core -c config.toml --credential <凭据密钥>
```

---

## 环境变量

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `HOST` | `0.0.0.0` | 后端监听地址 |
| `PORT` | `11211` | 后端/前端端口 |
| `DATA_DIR` | `./data` | 数据库、网络配置、凭据文件、日志目录 |
| `APP_SECRET` | 自动生成 | JWT 签名 + 敏感字段加密主密钥（生产务必固定） |
| `JWT_TTL` | `86400` | 登录态有效期（秒） |
| `COOKIE_PERSIST` | `false` | 是否持久化登录令牌 Cookie；默认会话 Cookie，关闭浏览器即退出 |
| `COOKIE_SECURE` | `false` | 经 HTTPS 访问时设为 `true` |
| `TRUST_PROXY` | `false` | 是否信任反向代理的 `X-Forwarded-For` / `X-Real-IP`；仅置于可信反代之后时启用 |
| `SETUP_TOKEN` | 空 | 可选的首次初始化令牌；非空时 `/api/auth/setup` 必须携带该令牌 |
| `AUTH_LOG_ENABLED` | `true` | 是否写入供 fail2ban 采集的鉴权失败日志 |
| `AUTH_LOG_PATH` | `<DATA_DIR>/logs/auth.log` | 鉴权失败日志路径（容器内默认 `/data/logs/auth.log`） |
| `CORS_ORIGIN` | 空 | 允许的跨域来源，逗号分隔；同源部署可留空 |
| `FRONTEND_DIST` | `frontend/dist` | 前端静态资源目录 |
| `EASYTIER_CORE_PATH` | `easytier-core` | `easytier-core` 可执行文件路径 |
| `EASYTIER_CLI_PATH` | `easytier-cli` | `easytier-cli` 可执行文件路径 |
| `EASYTIER_DEFAULT_EXTERNAL_NODE` | `tcp://public.easytier.cn:11010` | 默认公共共享节点 |
| `EASYTIER_RPC_PORT_START` | `15888` | 每个网络实例 RPC 门户起始端口 |
| `EASYTIER_LISTEN_PORT_START` | `11010` | 监听起始端口 |
| `LOG_LEVEL` | `info` | 控制台日志级别 |
| `WEB_PORT` | `11211` | Docker Compose 宿主机 Web 端口（仅 compose 使用） |

> **端口与防火墙**：需要对外放行的只有共享节点的**监听端口**（`EASYTIER_LISTEN_PORT_START` 起，tcp/udp；若启用 `ws` 监听器则还需放行 `监听端口 + 1`）。
> 每个网络实例的 **RPC 门户端口**（`EASYTIER_RPC_PORT_START` 起，默认 `15888`）仅供控制台在容器内以 `easytier-cli -p 127.0.0.1:<port>` 调用，已绑定 `127.0.0.1`，**无需也不应对外开放**。

---

## API 概览

所有接口以 `/api` 为前缀，除 `/api/auth/status`、`/api/auth/setup`、`/api/auth/login`、`/api/system/health` 外均需登录（httpOnly Cookie）。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/auth/status` | 是否已初始化 |
| POST | `/api/auth/setup` | 初始化管理员 |
| POST | `/api/auth/login` / `logout` | 登录/登出 |
| GET | `/api/auth/me` | 当前用户（含动态验证码绑定状态） |
| POST | `/api/auth/change-password` | 修改密码 |
| GET | `/api/auth/totp` | 当前账号动态验证码状态 |
| POST | `/api/auth/totp/{setup,enable,disable}` | 绑定 / 确认 / 解绑动态验证码 |
| POST | `/api/users/:id/totp/reset` | 强制重置某用户的动态验证码（管理员） |
| GET | `/api/users` | 用户列表（管理员） |
| POST/PATCH/DELETE | `/api/users[/:id]` | 用户增改删（管理员） |
| POST | `/api/users/:id/reset-password` | 重置密码（管理员） |
| GET | `/api/users/selectable` | 分享可选用户列表 |
| GET/POST | `/api/networks` | 网络列表/创建 |
| GET/PATCH/DELETE | `/api/networks/:id` | 网络详情/更新/删除 |
| POST | `/api/networks/:id/{start,stop,restart}` | 启停/重启 |
| GET | `/api/networks/:id/{config,live,topology,peers,routes,logs,credentials,nodes}` | 网络运行信息 |
| GET/POST | `/api/networks/:id/shares` | 分享列表/新增分享（所有者或管理员） |
| DELETE | `/api/networks/:id/shares/:userId` | 取消分享 |
| POST | `/api/networks/:id/transfer` | 转移网络归属 |
| GET/POST | `/api/nodes` | 节点列表/创建（创建时自动签发凭据） |
| GET/PATCH/DELETE | `/api/nodes/:id` | 节点详情/更新/删除 |
| GET | `/api/nodes/:id/join` | 接入命令 / 配置 / 二维码数据 |
| POST | `/api/nodes/:id/rotate-credential` | 轮换节点凭据 |
| GET/POST | `/api/credentials` | 凭据列表/签发 |
| POST | `/api/credentials/:id/revoke` | 撤销凭据 |
| DELETE | `/api/credentials/:id` | 删除凭据记录 |
| GET | `/api/logs/audit` | 审计日志 |
| GET | `/api/logs/nodes` | 节点运行日志（分页检索） |
| GET | `/api/logs/stream` | 实时日志流（SSE） |
| DELETE | `/api/logs/nodes` | 清空节点日志 |
| GET | `/api/dashboard/{summary,traffic}` | 概览统计/流量曲线 |
| GET/PUT | `/api/system/settings` | EasyTier 运行参数与日志储存期限（管理员） |
| GET | `/api/system/{info,binaries}` | 系统信息/二进制检测 |

---

## 安全说明

- 管理员密码使用 **Argon2id**（64 MiB / 3 次迭代）哈希存储，并强制强密码策略。
- `network_secret`、`local_private_key`、凭据私钥等敏感字段使用 **AES-256-GCM** 加密后落库，密钥由 `APP_SECRET` 经 `scrypt` 派生。
- 登录态使用 httpOnly Cookie（SameSite=Lax），未配置 HTTPS 时请勿将 `COOKIE_SECURE` 设为误导性的 `true`，并在反向代理层启用 TLS。
- 登录页默认关闭浏览器密码自动填充与保存提示，并在登录成功后清空内存中的密码；登录令牌默认使用**会话 Cookie**（不带 `Max-Age`），关闭浏览器即失效。如需跨浏览器会话保持，可显式设置 `COOKIE_PERSIST=true`。
- 内置防爆破机制：同一账号 15 分钟内连续失败 5 次后锁定（60 秒起指数退避，单次最长 30 分钟）；同一来源 IP 10 分钟内失败 20 次后锁定 10 分钟。失败计数持久化到 SQLite，服务重启不会重置锁定。
- 支持 **TOTP 双因子认证**（Google Authenticator / Microsoft Authenticator / 1Password 等）：绑定后每次登录都必须输入 6 位动态码；密钥以 AES-256-GCM 加密入库，同一时间步的动态码不可重放。
- 鉴权失败会写入结构化日志（`<DATA_DIR>/logs/auth.log`），可直接对接宿主机 **fail2ban** 实现系统级 IP 封禁，详见下文。
- **运行日志脱敏**：EasyTier core 在部分日志中会打印完整配置，控制台在采集的唯一入口（入库 / SSE 实时推送 / 前端日志中心）统一把 `network_secret`、`local_private_key`、`credential_secret` 等值替换为 `***`，避免网络接入密钥与节点私钥通过日志外泄。
- **运行日志仅所有者可读**：`/api/logs/*`、`/api/networks/:id/logs` 与仪表盘的「最近错误日志」只对网络所有者和管理员开放；仅被分享（含 `manage` 权限）的用户无法读取，防止借日志拿到 `network_secret` 或私钥后越权接入网络。
- 只有在 `TRUST_PROXY=true` 时才信任 `X-Forwarded-For` / `X-Real-IP`；服务直接暴露时请保持 `false`，否则攻击者可伪造来源 IP 绕过登录限流。开启后优先采用 `X-Real-IP`，否则取 `X-Forwarded-For` **最右侧**的合法地址（最近的代理写入，客户端伪造的左侧值会被忽略）。
- 修改/重置密码后，所有旧登录令牌立即失效（JWT 与当前密码哈希绑定），无需等待 `JWT_TTL` 过期。
- 登录接口对不存在的用户名也执行同等代价的 Argon2 校验，避免通过响应时间差异枚举账号。
- 节点接入命令/配置（含网络密钥或凭据密钥）仅对网络的 owner/manage 开放，只读分享用户无法获取。
- 网络/节点 `flags` 的键名经过白名单校验，防止通过换行或 `[section]` 注入额外 TOML 配置。
- 所有响应附带 CSP、`X-Frame-Options: DENY`、`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer`、`Permissions-Policy` 等安全头；`COOKIE_SECURE=true` 时附加 HSTS。
- 数据库、WAL/SHM、网络配置与日志以 `0600` 权限创建（进程 `umask 077`），避免同机其他账号读取密码哈希或加密密钥。
- `/api/system/info`（含数据目录）、`/api/system/settings` 仅管理员可访问；`/api/system/health` 不返回版本/环境等指纹信息。
- **首次部署请务必在暴露到公网之前完成初始化**（`/setup`），或设置 `SETUP_TOKEN` 并在初始化页面填入，否则存在管理员账号被抢注的风险；也可通过 SSH 端口转发或仅内网访问完成初始化。

### 双因子认证（TOTP）

绑定入口：**系统设置 → 账号安全 →「动态验证码（TOTP 双因子）」**（所有登录用户都可访问该页并自助绑定）；管理员可在同一张卡片中开启「强制所有用户绑定动态验证码」。

- 绑定流程：点击「绑定动态验证码」→ 用认证器 App 扫描二维码（或手动输入密钥）→ 填入 App 显示的 6 位动态码确认。密钥在确认成功前不生效，避免绑错设备后被锁在门外。
- 登录流程：密码通过后，若账号已绑定，登录页会切换到动态码输入步骤；动态码错误、过期或重复使用都会计入登录失败次数（与内置锁定联动）。
- 解绑需要「密码 + 当前动态码」双重确认，防止会话被盗后直接关闭双因子。
- 用户丢失设备时，管理员可在 **系统设置 → 用户管理** 中点击「重置动态验证码」，该用户随后可用密码登录并重新绑定。
- 强制模式下，未绑定用户的其它接口会被后端拒绝（403 `TOTP_SETUP_REQUIRED`），前端会将其引导到账号安全页完成绑定。
- 绑定密钥使用 `APP_SECRET` 派生的密钥加密：**更换 `APP_SECRET` 会导致所有已绑定的动态码失效**，需要用户重新绑定。

### fail2ban 联动（可选，推荐的公网部署加固）

控制台的鉴权失败事件（`login_failed` / `totp_failed`）会写入 `<DATA_DIR>/logs/auth.log`，行格式固定：

```text
2026-01-02T03:04:05.678Z level=WARN event=login_failed ip=203.0.113.7 user=admin reason=bad_password ua="curl/8.0"
```

在**宿主机**按下列配置接入（只封控制台对外 Web 端口，避免误伤同机的 Harbor、EasyTier P2P 等端口）。

`/etc/fail2ban/filter.d/easytier-admin.conf`：

```ini
[Definition]
failregex = ^\S+ level=WARN event=(?:login_failed|totp_failed) ip=<HOST> user=\S+ reason=\S+
datepattern = ^%%Y-%%m-%%dT%%H:%%M:%%S
ignoreregex =
```

`/etc/fail2ban/action.d/easytier-admin-docker.conf`（封禁放在独立链上，避免 docker 重刷 `DOCKER-USER` 时丢失规则）：

```ini
[Definition]
actionstart = iptables -w -N f2b-etadmin-dk 2>/dev/null || true
              iptables -w -F f2b-etadmin-dk
              iptables -w -A f2b-etadmin-dk -j RETURN
              iptables -w -C DOCKER-USER -j f2b-etadmin-dk 2>/dev/null || iptables -w -I DOCKER-USER 1 -j f2b-etadmin-dk
actionstop  = iptables -w -D DOCKER-USER -j f2b-etadmin-dk 2>/dev/null || true
              iptables -w -F f2b-etadmin-dk 2>/dev/null || true
              iptables -w -X f2b-etadmin-dk 2>/dev/null || true
actionban   = iptables -w -I f2b-etadmin-dk 1 -s <ip> -p tcp -m conntrack --ctstate NEW --ctorigdstport <port> -j DROP
actionunban = for i in 1 2 3 4 5 6 7 8 9 10; do iptables -w -C f2b-etadmin-dk -s <ip> -p tcp -m conntrack --ctstate NEW --ctorigdstport <port> -j DROP 2>/dev/null || break; iptables -w -D f2b-etadmin-dk -s <ip> -p tcp -m conntrack --ctstate NEW --ctorigdstport <port> -j DROP; done

[Init]
# 控制台对外端口（反向代理监听端口），按实际部署修改
port = 443
```

`/etc/fail2ban/jail.d/easytier-admin.local`：

```ini
[easytier-admin]
enabled  = true
filter   = easytier-admin
# 宿主机上 DATA_DIR 挂载目录下的 logs/auth.log
logpath  = /path/to/easytier-admin/data/logs/auth.log
backend  = polling
maxretry = 5
findtime = 10m
bantime  = 1h
bantime.increment = true
bantime.factor    = 2
bantime.maxtime   = 1w
ignoreip = 127.0.0.1/8 ::1
action   = easytier-admin-docker[port="443"]
```

**bridge + 端口映射**时外部流量走 `FORWARD` / `DOCKER-USER`，只封 `INPUT` 无效；**host 网络**部署则封 `INPUT` 即可（在 `actionban` 里追加 `iptables -w -I INPUT 1 -s <ip> -p tcp --dport <port> -j DROP`，并同步维护独立链）。默认规则：10 分钟内 5 次失败即封禁 1 小时，重复触发按 2 倍递增（上限 1 周）。

生效与排查：

```bash
sudo fail2ban-client -t && sudo systemctl restart fail2ban
fail2ban-client status easytier-admin
fail2ban-client set easytier-admin unbanip 1.2.3.4
iptables -n -L f2b-etadmin-dk
tail -f /var/log/fail2ban.log
```

注意：

- **必须让应用拿到真实客户端 IP**。若控制台位于 Nginx / Caddy 等反向代理之后，请设置 `TRUST_PROXY=true`，并在代理中写入 `X-Real-IP $remote_addr`（或追加式 `X-Forwarded-For`）；否则日志中的 IP 是代理地址，fail2ban 无法封禁真实来源（且可能误封代理）。
- 内置 `login_guard` 与 fail2ban 是互补关系：前者对账号/IP 做短时锁定（应用层，重启不丢），后者在防火墙层长期封禁扫描源 IP。
- 若容器访问日志挂载在非默认路径，用 `AUTH_LOG_PATH` 调整，并把 `--log` 指向宿主机对应路径。

### 残余风险与部署建议

- 容器当前以 root 运行，并需要 `NET_ADMIN` / `NET_RAW` 与 `/dev/net/tun`；Compose 已启用 `no-new-privileges`。如需进一步收敛，可改用非 root 用户并设置 `cap_drop: ALL` 后仅保留 `NET_ADMIN`、`NET_RAW`、`NET_BIND_SERVICE`（需同步调整 `/data` 与 `/dev/net/tun` 权限）。
- 登录锁定可被用于针对已知用户名的短期锁定 DoS；建议管理员使用不易猜测的用户名，并在反向代理/WAF 层叠加限流。
- 建议在 CI 中定期运行 `cargo audit` 与 `pnpm audit --prod`，及时跟进依赖安全公告。
- 若经反向代理部署，务必设置 `TRUST_PROXY=true`，并确保代理以 `X-Real-IP $remote_addr` 覆盖或使用追加式 `X-Forwarded-For`；否则登录限流会以代理 IP 为准，可能误伤或放大锁定。
- 建议启用 **安全模式（secure mode）**，共享节点固定 `local_private_key`，客户端可校验共享节点公钥，防止中间人。
- 临时凭据应遵循最小权限：默认不允许中继、不允许代理网段，并设置合理 TTL。

---

## 目录结构

```
.
├── backend/                 # Rust 后端（cargo crate）
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs          # 启动、优雅退出
│       ├── app.rs           # 路由装配、SPA/静态资源、CORS
│       ├── config.rs        # 环境变量与运行时设置
│       ├── db.rs            # rusqlite 连接与建表/查询
│       ├── error.rs         # 统一错误响应
│       ├── middleware.rs    # JWT 鉴权、限流、Cookie
│       ├── easytier/        # TOML 生成、CLI 封装、进程管理
│       ├── services/        # 网络/节点/凭据/日志/审计/指标/TOTP/鉴权日志
│       ├── routes/          # REST 路由 + SSE
│       └── util/            # 加解密、密码、TOTP、X25519、格式化
├── frontend/                # Vue3 前端
│   └── src/{views,components,stores,api,router,layouts,utils}
├── Dockerfile
├── docker-compose.yml
└── .env.example
```

---

## 注意事项

- 控制台需能执行 `easytier-core` 且具备创建 TUN 设备的权限；容器内需 `NET_ADMIN`、`NET_RAW` 与 `/dev/net/tun`。
- 每个网络会占用一个监听端口与一个 RPC 端口，端口由控制台自动分配并持久化，可在「系统设置」中调整起始端口。
- 网络实例的日志文件写入 `DATA_DIR/logs/<网络ID>/`，控制台同时通过 SSE 实时推送并写入数据库。
- 若 `easytier-core` 版本较旧，部分字段（如凭据、secure mode）可能不可用，界面会给出相应提示。

---

## 接入地址（peer）选择

节点接入命令中的 `-p <peer>` 是客户端与网络会合的关键，需满足「客户端与共享节点都能到达同一地址」：

| 场景 | 推荐的 `-p` |
| --- | --- |
| 客户端与共享节点在同一局域网 | 共享节点宿主机的局域网地址 + 映射端口，如 `tcp://192.168.3.88:11011` |
| 共享节点有公网 IP 且已开放端口 | 共享节点公网地址 + 端口，如 `tcp://<公网IP>:11011` |
| 共享节点在 NAT 后且无公网入口 | 一个双方都能连上的公共共享节点/中继，如 `tcp://<中继>:11010`（须同时将该地址填到网络的「初始 Peer」，让共享节点也连上去） |

实现细节：

- 生成接入命令时，peer 取值优先级为：**手动指定 > 映射监听器（mapped_listeners）> 初始 Peer（external_node）> 初始 Peer 列表 > 全局默认**；
- 可在「网络编辑 → 映射监听器」中填写共享节点的对外可达地址（如 `tcp://192.168.3.88:11011`），接入命令会自动采用；
- 也可在节点「接入」弹窗中直接修改「连接地址 (peer)」后重新生成；
- 若使用公共中继，务必把它同时配置为网络的「初始 Peer」，否则共享节点不会连接到该中继，客户端也就找不到它。

> 注意：`public.easytier.cn` 等公共节点可能因网络/区域原因不可用；请以实际可达地址为准。

---

## 安全模式（Secure Mode）与公钥锁定

本项目按官方 [安全模式](https://easytier.cn/guide/network/secure-mode.html) 说明生成网络与节点配置：

- **共享节点固定私钥**：新建网络时即生成并持久化 `local_private_key`（AES-256-GCM 加密落库），写入共享节点配置的 `[secure_mode]`，避免其重启后公钥变化导致客户端锁定失效。
- **`network_secret` 强加密转换（场景一）**：开启安全模式时**必须显式设置网络密钥**；用户输入的明文经 **Argon2id（64 MiB / 3 次迭代）+ 随机盐**派生为真正的 `network_secret`，明文不落库、不落配置，落库的是派生值的 AES-256-GCM 密文。
- **节点类型**：**固定节点**用该 `network_secret` 接入（配置内含派生后的密钥，**不需要** `--credential`）；**临时节点**用凭据接入（配置**不含** `network_secret`，命令行传 `--credential`）。
- **关闭安全模式即不输出**：网络关闭「安全模式」后，生成的配置不再包含 `[secure_mode]`，也不会附带私钥。
- **客户端锁定共享节点公钥（场景二）**：当节点的接入地址（peer）指向本共享节点自身（`映射监听器` / 本机监听地址）时，控制台会自动把该共享节点公钥写入客户端配置：

  ```toml
  [secure_mode]
  enabled = true

  [[peer]]
  uri = "tcp://shared-node.example.com:11011"
  peer_public_key = "<共享节点公钥-base64>"
  ```

  若 peer 是公共中继（`external_node` / 默认 `public.easytier.cn`）等无法获知公钥的地址，则**不会**写入 `peer_public_key`，节点接入弹窗会提示「未锁定」，你可在配置文件中手动补充 `peer_public_key`。
- **临时凭据（场景三）保留**：客户端配置同样包含 `[secure_mode] enabled = true`，凭据通过命令行 `--credential` 传入（`--credential` 隐式开启安全模式，无需 `network_secret`）；默认不允许中继、不允许代理网段，需显式放开。
- `local_private_key` 与 `local_public_key` 会**成对写入**配置。官方新版可只给私钥（自动派生公钥），但 EasyTier 2.6.x 的 `SecureModeConfig::public_key()` 在 `local_public_key` 缺失时会报 `local public key is not set`，因此控制台显式写出由私钥派生的公钥，兼容新旧版本。接入弹窗中展示的「共享节点公钥 / 本节点公钥」即来自同一密钥对，用于 `peer_public_key` 锁定与核对。

> 凭据功能要求整条链路都支持安全模式：**未开启安全模式的网络无法签发凭据**，控制台会直接拒绝创建凭据（节点创建随之回滚）。

---

## 临时凭据的启动方式（重要）

EasyTier 2.x 中，**临时凭据必须通过命令行 `--credential` 传入**。配置文件里的 `[secure_mode] enabled = true` 只开启安全模式，不包含凭据本身，因此仅用配置文件启动会报：

```
authentication failed: invalid proof and unknown credential
```

因此：

- 推荐直接使用控制台「接入」弹窗中的**一键运行命令**；
- 若想用配置文件，请用以下方式启动（即把凭据作为命令行参数）：

```bash
easytier-core -c config.toml --credential <凭据密钥>
```

控制台「配置文件」标签页已内置该提示与可复制的启动命令。

---

## 许可证

本项目基于 [MIT 许可证](./LICENSE) 开源。

本项目仅用于管理 EasyTier，EasyTier 本身遵循其仓库许可证。
