<div align="center">

<img src="icon.svg" alt="Hermes Router" width="96" />

# Hermes Router

**自托管、OpenAI 兼容的多上游 AI 网关 —— 单个 Rust 二进制。**

[![GitHub](https://img.shields.io/badge/GitHub-lioisme%2Fhermes--router-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router)
[![Release](https://img.shields.io/badge/release-v0.0.4-2ea44f?style=flat)](https://github.com/lioisme/hermes-router/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-2496ed?style=flat&logo=docker&logoColor=white)](https://github.com/lioisme/hermes-router/pkgs/container/hermes-router)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-2ea44f?style=flat&logo=opensourceinitiative&logoColor=white)](#license)
[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)

[![QQ Group](https://img.shields.io/badge/QQ-469178665-12B7F5?style=flat&logo=tencentqq&logoColor=white)](https://qm.qq.com/q/4nVsqngg1y)
[![Telegram](https://img.shields.io/badge/Telegram-Join-26A5E4?style=flat&logo=telegram&logoColor=white)](https://t.me/+yLS1NDNlAbVmMThl)

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Português](README.pt.md)

</div>

> **名称说明** —— Hermes Router 是独立的自托管 AI 网关，与 Hermes Agent
> 或任何其他使用“Hermes”名称的产品、项目均无关联、背书或隶属关系。名称相同纯属巧合。

## 为什么选择 Hermes Router

各家 AI 厂商的 API、配额与计费模型互不兼容。Hermes Router 在它们前面提供
**一个 OpenAI 兼容端点** —— 带钱包计量计费、按用户密钥、路由策略与 Web 控制台，
并以**单个 Rust 二进制**交付（控制台已内嵌）。

- **一个二进制** —— Rust + rustls + 内置 SQLite。Linux 构建为静态 musl；
  Android 构建附带 `libc++_shared.so`。支持 Linux、Windows、macOS 与 Android，
  并提供 Magisk 模块。
- **透明代理** —— 未知请求参数（推理控制、厂商私有选项、`top_k` 等）原样透传；
  同协议请求体不做二次编码。
- **强制计费** —— 每次推理都经过同一个 invoker：校验余额、路由、调用、计量、记账，
  无法绕过。
- **面向运维** —— `/metrics`、带 request ID 的结构化日志、运行时设置、
  SQLite 单写者安全，以及面向存量库的离线 schema 迁移命令。

## 界面截图

| 用量总览 | 账单 |
|---|---|
| ![用量总览](docs/assets/usage.png) | ![账单](docs/assets/billing.png) |

| 市场观察 |
|---|
| ![市场观察](docs/assets/rankings.png) |

## 功能

- **5 家本仓驱动** —— anthropic、custom、deepseek、gemini、openai。支持四种
  入口协议：OpenAI Chat Completions、OpenAI Responses、Anthropic Messages、
  Gemini。`custom` 驱动可接入其他任何 OpenAI 兼容端点或 Anthropic/Gemini
  端点。公开的 `hermes-driver` bundle 另含 17 家厂商驱动（AgentRouter、Agnes、
  AMD、B.AI、Index-Translate、Cloudflare Workers AI、MiniMax、
  ModelScope、Moonshot、MOSS、NVIDIA NIM、Ollama、OpenCode、OpenRouter、
  SenseNova、Xiaomi、Z.AI），单个二进制仍服务全部提供商。
- **模型与路由** —— 平台模型路由到跨厂商的上游模型，支持两种路由策略
  （`ordered`、`weighted`）；提供商选择凭证策略（`rotate`、`ordered`、`weighted`），
  并按优先级、权重与位置调度。
- **提供商出网代理** —— HTTP(S)、SOCKS5/SOCKS5H 或 `vless://`（TCP 目标，RAW/TCP 或 WebSocket）。
  REALITY 需 `sni` 和 `pbk`，不支持 `pqv`；Vision 仅支持 RAW/TCP 上的 TLS 1.3 或 REALITY。
  代理地址加密保存，列表仅显示掩码提示。
- **容量饱和** —— 只短暂标记繁忙，不计入提供商错误率，也不触发整个提供商的熔断。
- **请求内故障转移** —— 失败尝试在责任分类允许时于同一请求内顺延到下一候选；
  已分类失败写入有界进程内冷却态（重启清除、管理员可重置）；持久可用性由凭证的
  启用开关控制。
- **按用户 API 密钥** —— `sk-…` 密钥支持启停/删除、自助 reveal 与可配置数量上限。
- **用量与计费分析** —— 调用日志、汇总、按日与时间序列报表，时区感知，
  按密钥归因，缓存 token 计量。
- **钱包经济** —— micro-USD 余额、支付提供商充值、兑换码、提现、邀请与活动。
- **可撤销会话** —— JWT access + refresh token 每次请求都对着数据库校验，
  不设跨请求缓存；会话是可吊销的行记录，强制下线递增 `token_version`
  （吊销全部会话）。
- **Web 控制台** —— Vue 3 + shadcn-vue，亮/暗主题，五种语言，内嵌于二进制。
  管理面覆盖提供商、模型、路由、用量、支付、邮件、公告、OAuth 与识别规则。

## 安装

### Docker（推荐）

```bash
docker volume create hermes-router-data
# 一次性建库（服务本身从不自动迁移）：
docker run --rm -v hermes-router-data:/data ghcr.io/lioisme/hermes-router:latest migrate
docker run -d --name hermes-router \
  -p 127.0.0.1:2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

无需环境变量。主密钥与 JWT 密钥会在数据卷内自动生成；数据库须在首次启动前用
`migrate` 命令创建一次。多架构镜像：`linux/amd64` 与 `linux/arm64`。

### 发布二进制

从 [Releases](https://github.com/lioisme/hermes-router/releases) 下载对应平台压缩包。
共发布 8 个目标：Linux / Windows / macOS / Android × amd64 / arm64。
Linux 为静态 musl 二进制。

```bash
tar xzf hermes-router-server-linux-amd64.tar.gz
cd hermes-router-server-linux-amd64
./hermes-router migrate
./hermes-router --bind 127.0.0.1 --port 2017
```

Android 压缩包附带 `libc++_shared.so`，运行时使用
`LD_LIBRARY_PATH=. ./hermes-router migrate && LD_LIBRARY_PATH=. ./hermes-router --port 2017`。

### Magisk 模块（Android）

在 Magisk 应用中刷入 `hermes-router-magisk-arm64-v8a.zip`（或 `x86_64`）并重启。
网关随开机启动，日志写入 `/data/adb/hermes-router/server.log`；可选设置位于
`/data/adb/hermes-router/config.env`（首次启动自动生成可用默认值）。
启动后运行 `/data/adb/modules/hermes-router/verify.sh` 检查 `/ready` 并打印日志尾部。

### 从源码构建

> 任何 Cargo 命令之前**先构建前端**：控制台在编译期内嵌，缺少 `webui/dist` 会构建失败。
>
> 将 `hermes-router`、`hermes-core`、`hermes-driver` 与 `hermes-web` 放在同级目录；
> 三个跨仓 revision 分别固定在 `.github/` 下。

```bash
git clone https://github.com/lioisme/hermes-router.git hermes-router
git clone https://github.com/lioisme/hermes-core.git hermes-core
git clone https://github.com/lioisme/hermes-driver.git hermes-driver
git clone https://github.com/lioisme/hermes-web.git hermes-web
cd hermes-router
git -C ../hermes-core checkout --detach "$(tr -d '\r\n' < .github/hermes-core-revision)"
git -C ../hermes-driver checkout --detach "$(tr -d '\r\n' < .github/hermes-driver-revision)"
git -C ../hermes-web checkout --detach "$(tr -d '\r\n' < .github/hermes-web-revision)"
(cd ../hermes-web && npm ci && npm run build) && node scripts/webui_sync.mjs
cargo build --release -p hermes-router-server
# 二进制：target/release/hermes-router
```

## 快速开始

```bash
./hermes-router migrate --db hermes-router.db   # 一次性建库
./hermes-router --db hermes-router.db --bind 127.0.0.1  # http://127.0.0.1:2017
```

`/health` 只检查存活；接收流量前要求 `/ready` 成功且 JSON 为 `ready: true`。推理走 `/v1`、`/v1beta`，账户与管理走 `/api/v1`、`/api/v1/admin`。

服务运行时从不创建或迁移数据库；请先运行一次 `migrate`（schema 升级后也需运行）。
在浏览器中注册第一个账户 —— 首个注册用户即管理员。端口、密钥、会话均有可用
默认值；需要覆盖时再看 `.env.example`。

然后打开控制台，创建**提供商**（驱动 + Base URL + 凭证）、**上游模型**、
带定价的**平台模型**，并为账户充值（钱包调整或兑换码）。
为调用方创建 `sk-…` 密钥后调用：

```bash
curl http://127.0.0.1:2017/v1/chat/completions \
  -H "Authorization: Bearer sk-…" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "my-model",
    "messages": [{ "role": "user", "content": "Hello!" }]
  }'
```

## 配置

服务器读取的每个键都在 [`.env.example`](.env.example) 中有说明。
优先级：命令行参数 > 环境变量 > 配置文件 > 默认值。
独立二进制支持 `--db`、`--config`、`--bind`、`--port`、`--public-base-url`、`--console-base-url`
与 `--trusted-proxy`；`hermes-router migrate` 对存量库执行一次性 schema 迁移。
完整参考见 [docs/CONFIGURATION.md](docs/CONFIGURATION.md)。

内嵌 `hermes-web` 时不设 `VITE_API_BASE_URL`，默认同源；0.0.4 分离构建时填一个网关 origin。
`HERMES_ROUTER_CORS_ALLOWED_ORIGINS` 用逗号列出精确的控制台来源（预检缓存 600 秒）；
`HERMES_ROUTER_CONSOLE_BASE_URL` 用于 OAuth 和支付回跳，不开启 CORS。

**仅开发版：** 可按顺序用逗号列出同一部署的可信网关 origin，先匿名探测 `/ready`。
用户不能改址，故障时只可重试安全读取，不重放写请求。开发版另有 JWT 鉴权的 SSE 列表通知、
路由治理六个标签页，以及公开 `/models` 页的手动卡片与表格切换。

## 项目家族

| 仓库 | 职责 |
|---|---|
| [hermes-router](https://github.com/lioisme/hermes-router) | 网关宿主：业务域、API、控制台内嵌、部署。 |
| [hermes-core](https://github.com/lioisme/hermes-core) | 可复用 Rust 基础设施：路由、计价、用量、协议适配与驱动契约。 |
| [hermes-driver](https://github.com/lioisme/hermes-driver) | 公开提供商驱动：厂商集成，单一接线 bundle。 |
| [hermes-web](https://github.com/lioisme/hermes-web) | Web 控制台：Vue 3 应用，可由网关内嵌或静态托管。 |

## 文档

- [文档索引](docs/README.md)
- [架构](docs/ARCHITECTURE.md) · [核心边界](docs/CORE_BOUNDARY.md)
- [API](docs/API.md) · [配置](docs/CONFIGURATION.md)
- [驱动](docs/DRIVERS.md) · [路由](docs/ROUTING.md) · [计费](docs/BILLING.md)
- [营销](docs/MARKETING.md) · [数据](docs/DATA.md)
- [凭证](docs/CREDENTIALS.md) · [协议](docs/PROTOCOLS.md)
- [运维](docs/OPERATIONS.md) · [开发](docs/DEVELOPMENT.md)
- [Web 控制台](https://github.com/lioisme/hermes-web) · [术语](docs/TERMS.md)
- [更新日志](CHANGELOG.md) · [贡献指南](CONTRIBUTING.md) · [安全策略](SECURITY.md)

## 社区

[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)
[![Issues](https://img.shields.io/badge/issues-GitHub-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router/issues)

## 许可证

本项目以 [GNU Affero General Public License v3.0 only](LICENSE)
（AGPL-3.0-only）授权。网络用户可在 [hermes-router](https://github.com/lioisme/hermes-router)、[hermes-core](https://github.com/lioisme/hermes-core) 与 [hermes-driver](https://github.com/lioisme/hermes-driver) 仓库获取对应源码。
