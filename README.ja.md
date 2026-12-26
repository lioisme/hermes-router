<div align="center">

<img src="icon.svg" alt="Hermes Router" width="96" />

# Hermes Router

**セルフホスト型・OpenAI 互換のマルチプロバイダー AI ゲートウェイ —— 単一の Rust バイナリ。**

[![GitHub](https://img.shields.io/badge/GitHub-lioisme%2Fhermes--router-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router)
[![Release](https://img.shields.io/badge/release-v0.0.4-2ea44f?style=flat)](https://github.com/lioisme/hermes-router/releases)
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
  `hermes-driver` バンドルには 17 のベンダードライバー（AgentRouter、Agnes、
  AMD、B.AI、Index-Translate、Cloudflare Workers AI、MiniMax、
  ModelScope、Moonshot、MOSS、NVIDIA NIM、Ollama、OpenCode、OpenRouter、
  SenseNova、Xiaomi、Z.AI）が含まれ、1 つのバイナリですべてを提供します。
- **モデルとルーティング** —— プラットフォームモデルをプロバイダー横断の上流モデルへ
  ルーティング。ルーティングポリシーは `ordered` と `weighted` の 2 種類で、
  プロバイダーはクレデンシャルポリシー（`rotate`、`ordered`、`weighted`）を選び、
  優先度・重み・位置でスケジュールします。
- **プロバイダーの送信プロキシ** —— HTTP(S)、SOCKS5/SOCKS5H、`vless://`（TCP 宛て、RAW/TCP または WebSocket）。
  REALITY は `sni` と `pbk` が必須で `pqv` は非対応。Vision は RAW/TCP 上の TLS 1.3 または REALITY のみです。
  URL は暗号化して保存し、一覧ではマスクします。
- **容量不足** —— 一時的なビジー状態のみを記録し、チャネルのエラー率や全体の遮断には影響しません。
- **リクエスト単位のフェイルオーバー** —— 失敗した試行は責任分類が許す場合に
  同じリクエスト内で次の候補へ進みます。分類済み失敗は有界なプロセス内クールダウン
  状態に反映され（再起動で消去、管理者がリセット可能）、永続的な可用性は
  クレデンシャルの有効スイッチで制御します。
- **ユーザー別 API キー** —— `sk-…` キーの有効化/無効化/削除、セルフサービス reveal、
  キー数上限の設定。
- **使用量と課金分析** —— 呼び出しログ、集計、日次・時系列レポート、タイムゾーン対応、
  キー別帰属、キャッシュトークン計量。
- **ウォレット経済** —— micro-USD 残高、決済プロバイダー経由のチャージ、ギフトコード、
  出金、招待、報酬アクティビティ。
- **取り消し可能なセッション** —— JWT access + refresh トークンはリクエストごとにデータベースで
  検証され、リクエスト横断キャッシュはありません。セッションは失効可能な行で、
  強制ログアウトは `token_version` を進めて全セッションを無効化します。
- **Web コンソール** —— Vue 3 + shadcn-vue、ライト/ダーク、5 言語、バイナリに組み込み。
  管理画面はプロバイダー、モデル、ルーティング、使用量、決済、メール、お知らせ、
  OAuth、識別ルールをカバー。

## インストール

### Docker（推奨）

```bash
docker volume create hermes-router-data
# 初回のデータベース作成（サーバーは実行時に自動移行しません）:
docker run --rm -v hermes-router-data:/data ghcr.io/lioisme/hermes-router:latest migrate
docker run -d --name hermes-router \
  -p 127.0.0.1:2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

環境変数は不要です。マスターキーと JWT キーはデータボリューム内で自動生成されます。
データベースは最初の起動前に `migrate` コマンドで一度だけ作成してください。
マルチアーキテクチャ: `linux/amd64` と `linux/arm64`。

### リリースバイナリ

[Releases](https://github.com/lioisme/hermes-router/releases) から対象プラットフォームの
アーカイブをダウンロードしてください。Linux / Windows / macOS / Android × amd64 / arm64 の
8 ターゲットを公開しています。Linux は静的 musl バイナリです。

```bash
tar xzf hermes-router-server-linux-amd64.tar.gz
cd hermes-router-server-linux-amd64
./hermes-router migrate
./hermes-router --bind 127.0.0.1 --port 2017
```

Android アーカイブには `libc++_shared.so` が同梱されます。
`LD_LIBRARY_PATH=. ./hermes-router migrate && LD_LIBRARY_PATH=. ./hermes-router --port 2017` で実行してください。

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
> `hermes-router`、`hermes-core`、`hermes-driver`、`hermes-web` を兄弟ディレクトリに
> 置きます。各リビジョンは `.github/` に固定されています。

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
# バイナリ: target/release/hermes-router
```

## クイックスタート

```bash
./hermes-router migrate --db hermes-router.db   # 初回のデータベース作成
./hermes-router --db hermes-router.db --bind 127.0.0.1  # http://127.0.0.1:2017
```

`/health` は生存確認用です。配信前に `/ready` の成功と JSON の `ready: true` を確認します。推論は `/v1` と `/v1beta`、アカウント・管理は `/api/v1` と `/api/v1/admin` です。

サーバーは実行時にデータベースを作成・移行しません。最初に一度 `migrate` を実行して
ください（スキーマ更新後も同様）。ブラウザで最初のアカウントを登録してください ——
最初の登録ユーザーが管理者になります。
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
`--public-base-url`、`--console-base-url`、`--trusted-proxy` を受け付けます。
`hermes-router migrate` は既存データベース向けの一度限りの schema 移行です。
完全なリファレンスは [docs/CONFIGURATION.md](docs/CONFIGURATION.md) を参照してください。

内蔵の `hermes-web` は `VITE_API_BASE_URL` を未設定にして同一オリジンを使用します。
0.0.4 を別配信する場合はゲートウェイのオリジンを一つ指定します。`HERMES_ROUTER_CORS_ALLOWED_ORIGINS` は
コンソールのオリジンをカンマ区切りで完全一致させます（プリフライト 600 秒）。
`HERMES_ROUTER_CONSOLE_BASE_URL` は OAuth・決済後の戻り先で、CORS 設定ではありません。

**開発版のみ：** 同じデプロイの信頼済みオリジンをカンマ区切りで指定し、順に匿名で `/ready` を確認します。
利用者による接続先変更は不可で、障害時には安全な読み取りのみ再試行し、書き込みは再送しません。
JWT 認証の一覧用 SSE 通知、ルーティング管理の 6 タブ、公開 `/models` のカード・表の手動切り替えも開発版の機能です。

## プロジェクトファミリー

| リポジトリ | 役割 |
|---|---|
| [hermes-router](https://github.com/lioisme/hermes-router) | ゲートウェイホスト: アプリケーションドメイン、API、コンソール組み込み、デプロイ。 |
| [hermes-core](https://github.com/lioisme/hermes-core) | 再利用可能な Rust 基盤: ルーティング、価格計算、使用量、プロトコルアダプター、ドライバー契約。 |
| [hermes-driver](https://github.com/lioisme/hermes-driver) | 公開プロバイダードライバー：ベンダー統合を単一バンドルで提供。 |
| [hermes-web](https://github.com/lioisme/hermes-web) | Web コンソール：ゲートウェイに組み込むか静的ホストできる Vue 3 アプリ。 |

## ドキュメント

- [ドキュメント索引](docs/README.md)
- [アーキテクチャ](docs/ARCHITECTURE.md) · [コア境界](docs/CORE_BOUNDARY.md)
- [API](docs/API.md) · [設定](docs/CONFIGURATION.md)
- [ドライバー](docs/DRIVERS.md) · [ルーティング](docs/ROUTING.md) · [課金](docs/BILLING.md)
- [マーケティング](docs/MARKETING.md) · [データ](docs/DATA.md)
- [クレデンシャル](docs/CREDENTIALS.md) · [プロトコル](docs/PROTOCOLS.md)
- [運用](docs/OPERATIONS.md) · [開発](docs/DEVELOPMENT.md)
- [Web コンソール](https://github.com/lioisme/hermes-web) · [用語](docs/TERMS.md)
- [変更履歴](CHANGELOG.md) · [コントリビューション](CONTRIBUTING.md) · [セキュリティポリシー](SECURITY.md)

## コミュニティ

[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)
[![Issues](https://img.shields.io/badge/issues-GitHub-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router/issues)

## ライセンス

[GNU Affero General Public License v3.0 only](LICENSE)（AGPL-3.0-only）で
ライセンスされています。ネットワークユーザーは [hermes-router](https://github.com/lioisme/hermes-router)、[hermes-core](https://github.com/lioisme/hermes-core)、[hermes-driver](https://github.com/lioisme/hermes-driver) リポジトリで対応するソースコードを取得できます。
