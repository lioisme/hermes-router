<div align="center">

<img src="icon.svg" alt="Hermes Router" width="96" />

# Hermes Router

**セルフホスト型・OpenAI 互換のマルチプロバイダー AI ゲートウェイ —— 単一の Rust バイナリ。**

[![GitHub](https://img.shields.io/badge/GitHub-lioisme%2Fhermes--router-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router)
[![Release](https://img.shields.io/badge/release-v0.0.3-2ea44f?style=flat)](https://github.com/lioisme/hermes-router/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-2496ed?style=flat&logo=docker&logoColor=white)](https://github.com/lioisme/hermes-router/pkgs/container/hermes-router)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-2ea44f?style=flat&logo=opensourceinitiative&logoColor=white)](#license)
[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)

[![QQ Group](https://img.shields.io/badge/QQ-469178665-12B7F5?style=flat&logo=tencentqq&logoColor=white)](https://qm.qq.com/q/4nVsqngg1y)
[![Telegram](https://img.shields.io/badge/Telegram-Join-26A5E4?style=flat&logo=telegram&logoColor=white)](https://t.me/+yLS1NDNlAbVmMThl)

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Português](README.pt.md)

</div>

> **名称について** —— Hermes Router は独立したセルフホスト型 AI ゲートウェイです。
> Hermes Agent をはじめ、「Hermes」という名称を使用する他の製品・プロジェクトとは
> 提携・承認・関連はありません。名称の一致は偶然です。

## Hermes Router を選ぶ理由

AI プロバイダーの API、クォータ、課金モデルは互換性がありません。Hermes Router は
それらの前に**単一の OpenAI 互換エンドポイント**を置きます —— ウォレット課金、
ユーザー別 API キー、ルーティングポリシー、Web コンソールを備え、
**単一の Rust バイナリ**（コンソール組み込み）として配布されます。

- **単一バイナリ** —— Rust + rustls + 組み込み SQLite。Linux は静的 musl、
  Android は `libc++_shared.so` を同梱。Linux / Windows / macOS / Android で動作し、
  Magisk モジュールも提供します。
- **透過プロキシ** —— 未知のリクエストパラメータ（推論制御、プロバイダー固有オプション、
  `top_k` など）をそのまま転送。同一プロトコルの本文は再エンコードしません。
- **強制課金** —— すべての推論呼び出しは単一の invoker を通り、残高確認・ルーティング・
  呼び出し・計量・記録を行います。回避できません。
- **運用向け** —— `/metrics`、request ID 付き構造化ログ、実行時設定、
  SQLite 単一ライターの安全性、既存データベース向けのオフライン schema 移行コマンド。

## スクリーンショット

| 使用量概要 | 請求 |
|---|---|
| ![使用量概要](docs/assets/usage.png) | ![請求](docs/assets/billing.png) |

| 市場観測 |
|---|
| ![市場観測](docs/assets/rankings.png) |

## 機能

- **5 つのファーストパーティドライバー** —— anthropic、custom、deepseek、gemini、
  openai。入口プロトコルは OpenAI Chat Completions、OpenAI Responses、
  Anthropic Messages、Gemini の 4 種類。`custom` ドライバーで他の
  OpenAI 互換 / Anthropic / Gemini エンドポイントにも接続できます。公開の
  `hermes-driver` バンドルには 18 のベンダードライバー（AgentRouter、Agnes、
  AMD、B.AI、Index-Translate、Cloudflare Workers AI、Flovia、MiniMax、
  ModelScope、Moonshot、MOSS、NVIDIA NIM、Ollama、OpenCode、OpenRouter、
  SenseNova、Xiaomi、Z.AI）が含まれ、1 つのバイナリですべてを提供します。
- **モデルとルーティング** —— プラットフォームモデルをプロバイダー横断の上流モデルへ
  ルーティング。戦略は `priority_weight`、`weighted_round_robin`、`failover`、
  `random`、`least_inflight`、`least_cost`。エンドポイント単位のフェイルオーバーと
  プロセス内キーローテーション。
- **クレデンシャルヘルス** —— クレデンシャルとルートの状態は
  `active / cooling / open / retired` の四態で統一され、再起動後も保持されます。
  冷却と遮断は TTL で自動復帰し、退役は自動復帰しません。成功した呼び出しはヘルスチェックも兼ねます。
- **ユーザー別 API キー** —— `sk-…` キーの有効化/無効化/削除、セルフサービス reveal、
  キー数上限の設定。
- **使用量と課金分析** —— 呼び出しログ、集計、日次・時系列レポート、タイムゾーン対応、
  キー別帰属、キャッシュトークン計量。
- **ウォレット経済** —— micro-USD 残高、決済プロバイダー経由のチャージ、ギフトコード、
  出金、招待、報酬アクティビティ。
- **ステートレス認証** —— JWT access + refresh トークン。サーバー側セッションストアなし。
  強制ログアウトは `token_version` を進めて全セッションを無効化。
- **Web コンソール** —— Vue 3 + shadcn-vue、ライト/ダーク、5 言語、バイナリに組み込み。
  管理画面はプロバイダー、モデル、ルーティング、使用量、決済、メール、お知らせ、
  OAuth、識別ルールをカバー。

## インストール

### Docker（推奨）

```bash
docker run -d --name hermes-router \
  -p 2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

環境変数は不要です。データベース、マスターキー、JWT キーは初回起動時にデータボリューム内で
自動生成されます。マルチアーキテクチャ: `linux/amd64` と `linux/arm64`。

### リリースバイナリ

[Releases](https://github.com/lioisme/hermes-router/releases) から対象プラットフォームの
アーカイブをダウンロードしてください。Linux / Windows / macOS / Android × amd64 / arm64 の
8 ターゲットを公開しています。Linux は静的 musl バイナリです。

```bash
tar xzf hermes-router-server-linux-amd64.tar.gz
./hermes-router --port 2017
```

Android アーカイブには `libc++_shared.so` が同梱されます。
`LD_LIBRARY_PATH=. ./hermes-router --port 2017` で実行してください。

### Magisk モジュール（Android）

Magisk アプリで `hermes-router-magisk-arm64-v8a.zip`（または `x86_64`）をフラッシュして
再起動します。ゲートウェイは起動時に自動で立ち上がり、
`/data/adb/hermes-router/server.log` にログを書き出します。任意設定は
`/data/adb/hermes-router/config.env`（初回起動時に既定値付きで生成）に置きます。
起動後に `/data/adb/modules/hermes-router/verify.sh` を実行すると `/ready` を確認し、
ログ末尾を表示します。

### ソースからビルド

> すべての Cargo コマンドの前に**フロントエンドをビルド**してください。コンソールは
> コンパイル時に埋め込まれるため、`webui/dist` がないとビルドが失敗します。
>
> `hermes-router`、`hermes-core`、`hermes-driver` を兄弟ディレクトリに置きます。
> 各リビジョンは `.github/` に固定されています。

```bash
git clone https://github.com/lioisme/hermes-router.git hermes-router
git clone https://github.com/lioisme/hermes-core.git hermes-core
git clone https://github.com/lioisme/hermes-driver.git hermes-driver
cd hermes-router
git -C ../hermes-core checkout --detach "$(tr -d '\r\n' < .github/hermes-core-revision)"
git -C ../hermes-driver checkout --detach "$(tr -d '\r\n' < .github/hermes-driver-revision)"
(cd ../hermes-web && npm ci && npm run build) && node scripts/webui_sync.mjs
cargo build --release -p hermes-router-server
# バイナリ: target/release/hermes-router
```

## クイックスタート

```bash
./hermes-router            # http://127.0.0.1:2017
```

空のデータディレクトリでは、ゲートウェイがデータベースを作成・初期化します。
ブラウザで最初のアカウントを登録してください —— 最初の登録ユーザーが管理者になります。
ポート、キー、セッションには既定値があります。上書きが必要な場合のみ
`.env.example` を参照してください。

次にコンソールで**プロバイダー**（ドライバー + Base URL + キー）、**上流モデル**、
価格付きの**プラットフォームモデル**を作成し、アカウントに残高を付与します
（ウォレット調整またはギフトコード）。呼び出し用の `sk-…` キーを作成して実行:

```bash
curl http://127.0.0.1:2017/v1/chat/completions \
  -H "Authorization: Bearer sk-…" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "my-model",
    "messages": [{ "role": "user", "content": "Hello!" }]
  }'
```

## 設定

サーバーが読み取るすべてのキーは [`.env.example`](.env.example) に記載されています。
優先順位: コマンドライン引数 > 環境変数 > 設定ファイル > 既定値。
スタンドアロンバイナリは `--db`、`--config`、`--bind`、`--port`、
`--public-base-url`、`--trusted-proxy` を受け付けます。
`hermes-router migrate` は既存データベース向けの一度限りの schema 移行です。
完全なリファレンスは [docs/CONFIGURATION.md](docs/CONFIGURATION.md) を参照してください。

## プロジェクトファミリー

| リポジトリ | 役割 |
|---|---|
| [hermes-router](https://github.com/lioisme/hermes-router) | ゲートウェイホスト: アプリケーションドメイン、API、WebUI、デプロイ。 |
| [hermes-core](https://github.com/lioisme/hermes-core) | 再利用可能な Rust 基盤: ルーティング、価格計算、使用量、プロトコルアダプター、ドライバー契約。 |
| [hermes-driver](https://github.com/lioisme/hermes-driver) | 公開プロバイダードライバー：ベンダー統合を単一バンドルで提供。 |

## ドキュメント

- [ドキュメント索引](docs/README.md)
- [アーキテクチャ](docs/ARCHITECTURE.md) · [コア境界](docs/CORE_BOUNDARY.md)
- [API](docs/API.md) · [設定](docs/CONFIGURATION.md)
- [ドライバー](docs/DRIVERS.md) · [ルーティング](docs/ROUTING.md) · [課金](docs/BILLING.md)
- [マーケティング](docs/MARKETING.md) · [データ](docs/DATA.md)
- [クレデンシャル](docs/CREDENTIALS.md) · [プロトコル](docs/PROTOCOLS.md)
- [運用](docs/OPERATIONS.md) · [開発](docs/DEVELOPMENT.md)
- [WebUI](docs/WEBUI.md) · [デザイン](docs/DESIGN.md) · [用語](docs/TERMS.md)
- [変更履歴](CHANGELOG.md) · [コントリビューション](CONTRIBUTING.md) · [セキュリティポリシー](SECURITY.md)

## コミュニティ

[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)
[![Issues](https://img.shields.io/badge/issues-GitHub-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router/issues)

## ライセンス

[GNU Affero General Public License v3.0 only](LICENSE)（AGPL-3.0-only）で
ライセンスされています。ネットワークユーザーは [hermes-router](https://github.com/lioisme/hermes-router)、[hermes-core](https://github.com/lioisme/hermes-core)、[hermes-driver](https://github.com/lioisme/hermes-driver) リポジトリで対応するソースコードを取得できます。
