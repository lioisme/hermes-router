<div align="center">

<img src="icon.svg" alt="Hermes Router" width="96" />

# Hermes Router

**셀프 호스팅, OpenAI 호환 멀티 프로바이더 AI 게이트웨이 — 단일 Rust 바이너리.**

[![GitHub](https://img.shields.io/badge/GitHub-lioisme%2Fhermes--router-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router)
[![Release](https://img.shields.io/badge/release-v0.0.4-2ea44f?style=flat)](https://github.com/lioisme/hermes-router/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-2496ed?style=flat&logo=docker&logoColor=white)](https://github.com/lioisme/hermes-router/pkgs/container/hermes-router)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-2ea44f?style=flat&logo=opensourceinitiative&logoColor=white)](#license)
[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)

[![QQ Group](https://img.shields.io/badge/QQ-469178665-12B7F5?style=flat&logo=tencentqq&logoColor=white)](https://qm.qq.com/q/4nVsqngg1y)
[![Telegram](https://img.shields.io/badge/Telegram-Join-26A5E4?style=flat&logo=telegram&logoColor=white)](https://t.me/+yLS1NDNlAbVmMThl)

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Português](README.pt.md)

</div>

> **이름 안내** — Hermes Router는 독립적인 셀프 호스팅 AI 게이트웨이입니다.
> Hermes Agent 또는 “Hermes”라는 이름을 사용하는 다른 제품·프로젝트와
> 제휴, 보증, 관련이 없습니다. 이름이 같은 것은 우연입니다.

## Hermes Router를 선택하는 이유

AI 프로바이더마다 API, 할당량, 과금 모델이 호환되지 않습니다. Hermes Router는
그 앞에 **하나의 OpenAI 호환 엔드포인트**를 둡니다 — 지갑 과금, 사용자별 API 키,
라우팅 정책, 웹 콘솔을 갖추고 **단일 Rust 바이너리**(콘솔 내장)로 제공됩니다.

- **단일 바이너리** — Rust + rustls + 내장 SQLite. Linux는 정적 musl,
  Android는 `libc++_shared.so`를 동봉합니다. Linux, Windows, macOS, Android를
  지원하며 Magisk 모듈도 제공합니다.
- **투명 프록시** — 알 수 없는 요청 파라미터(추론 제어, 프로바이더 전용 옵션,
  `top_k` 등)를 그대로 전달합니다. 같은 프로토콜의 본문은 재인코딩하지 않습니다.
- **강제 과금** — 모든 추론 호출은 하나의 invoker를 거쳐 잔액 확인, 라우팅, 호출,
  계량, 기록을 수행합니다. 우회할 수 없습니다.
- **운영자 중심** — `/metrics`, request ID가 포함된 구조화 로그, 런타임 설정,
  SQLite 단일 작성자 안전성, 기존 데이터베이스를 위한 오프라인 schema 마이그레이션.

## 스크린샷

| 사용량 개요 | 청구 |
|---|---|
| ![사용량 개요](docs/assets/usage.png) | ![청구](docs/assets/billing.png) |

| 시장 관측 |
|---|
| ![시장 관측](docs/assets/rankings.png) |

## 기능

- **5개 자체 드라이버** — anthropic, custom, deepseek, gemini, openai. 진입
  프로토콜은 OpenAI Chat Completions, OpenAI Responses, Anthropic Messages,
  Gemini 4종. `custom` 드라이버로 다른 OpenAI 호환/Anthropic/Gemini
  엔드포인트에 연결할 수 있습니다. 공개 `hermes-driver` 번들에는 18개 벤더
  드라이버(AgentRouter, Agnes, AMD, B.AI, Index-Translate, Cloudflare Workers
  AI, MiniMax, ModelScope, Moonshot, MOSS, NVIDIA NIM, Ollama,
  OpenCode, OpenRouter, SenseNova, Xiaomi, Z.AI)가 포함되어 하나의
  바이너리로 모든 공급자를 제공합니다.
- **모델과 라우팅** — 플랫폼 모델을 프로바이더 전반의 업스트림 모델로 라우팅하며,
  라우팅 정책은 `ordered`와 `weighted` 두 가지입니다. 프로바이더는 자격 증명 정책
  (`rotate`, `ordered`, `weighted`)을 선택하고 우선순위·가중치·위치로 스케줄합니다.
- **공급자 송신 프록시** — HTTP(S), SOCKS5/SOCKS5H 또는 `vless://`(TCP 대상, RAW/TCP 또는 WebSocket).
  REALITY는 `sni`와 `pbk`가 필요하며 `pqv`는 지원하지 않습니다. Vision은 RAW/TCP의 TLS 1.3 또는 REALITY만 지원합니다.
  URL은 암호화해 저장하고 목록에서는 마스킹합니다.
- **용량 포화** — 일시적인 사용 중 표시만 남기며 채널 오류율 집계나 채널 전체 차단에 반영되지 않습니다.
- **요청 단위 페일오버** — 실패한 시도는 책임 분류가 허용할 때 같은 요청 안에서 다음
  후보로 넘어갑니다. 분류된 실패는 유한한 프로세스 내 쿨다운 상태에 반영되며
  (재시작 시 초기화, 관리자가 재설정 가능), 지속적 가용성은 자격 증명 활성 스위치로
  제어합니다.
- **사용자별 API 키** — `sk-…` 키의 활성화/비활성화/삭제, 셀프서비스 reveal,
  설정 가능한 키 개수 상한.
- **사용량 및 과금 분석** — 호출 로그, 요약, 일별·시계열 보고서, 시간대 인식,
  키별 귀속, 캐시 토큰 계량.
- **지갑 경제** — micro-USD 잔액, 결제 프로바이더 충전, 기프트 코드, 출금, 초대, 보상 활동.
- **취소 가능한 세션** — JWT access + refresh 토큰은 요청마다 데이터베이스로 검증하며
  요청 간 캐시가 없습니다. 세션은 폐기 가능한 행이며 강제 로그아웃은
  `token_version`을 올려 모든 세션을 무효화합니다.
- **웹 콘솔** — Vue 3 + shadcn-vue, 라이트/다크, 5개 언어, 바이너리에 내장.
  관리 화면은 프로바이더, 모델, 라우팅, 사용량, 결제, 메일, 공지, OAuth, 식별 규칙을 포함합니다.

## 설치

### Docker(권장)

```bash
docker volume create hermes-router-data
# 최초 데이터베이스 생성(서버는 런타임에 자동 마이그레이션하지 않습니다):
docker run --rm -v hermes-router-data:/data ghcr.io/lioisme/hermes-router:latest migrate
docker run -d --name hermes-router \
  -p 127.0.0.1:2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

환경 변수가 필요하지 않습니다. 마스터 키와 JWT 키는 데이터 볼륨 안에서 자동 생성됩니다.
데이터베이스는 첫 시작 전에 `migrate` 명령으로 한 번 생성해야 합니다.
멀티 아키텍처: `linux/amd64`, `linux/arm64`.

### 릴리스 바이너리

[Releases](https://github.com/lioisme/hermes-router/releases)에서 플랫폼별 아카이브를
내려받으세요. Linux / Windows / macOS / Android × amd64 / arm64, 총 8개 타깃을
배포합니다. Linux는 정적 musl 바이너리입니다.

```bash
tar xzf hermes-router-server-linux-amd64.tar.gz
cd hermes-router-server-linux-amd64
./hermes-router migrate
./hermes-router --bind 127.0.0.1 --port 2017
```

Android 아카이브에는 `libc++_shared.so`가 포함됩니다.
`LD_LIBRARY_PATH=. ./hermes-router migrate && LD_LIBRARY_PATH=. ./hermes-router --port 2017`로 실행하세요.

### Magisk 모듈(Android)

Magisk 앱에서 `hermes-router-magisk-arm64-v8a.zip`(또는 `x86_64`)을 플래시하고
재부팅하세요. 게이트웨이는 부팅 시 시작되며
`/data/adb/hermes-router/server.log`에 로그를 남깁니다. 선택 설정은
`/data/adb/hermes-router/config.env`(첫 부팅 시 기본값으로 생성)에 있습니다.
부팅 후 `/data/adb/modules/hermes-router/verify.sh`를 실행하면 `/ready`를 확인하고
로그 끝부분을 출력합니다.

### 소스에서 빌드

> 모든 Cargo 명령 전에 **프론트엔드를 먼저 빌드**하세요. 콘솔은 컴파일 시 내장되므로
> `webui/dist`가 없으면 빌드가 실패합니다.
>
> `hermes-router`, `hermes-core`, `hermes-driver`, `hermes-web`을 형제 디렉터리로 두세요.
> 각 리비전은 `.github/`에 고정되어 있습니다.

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
# 바이너리: target/release/hermes-router
```

## 빠른 시작

```bash
./hermes-router migrate --db hermes-router.db   # 최초 데이터베이스 생성
./hermes-router --db hermes-router.db --bind 127.0.0.1  # http://127.0.0.1:2017
```

`/health`는 생존 확인용입니다. 트래픽을 받기 전에 `/ready` 성공과 JSON의 `ready: true`를 확인하세요. 추론은 `/v1`, `/v1beta`, 계정과 관리는 `/api/v1`, `/api/v1/admin`을 사용합니다.

서버는 런타임에 데이터베이스를 생성하거나 마이그레이션하지 않습니다. 먼저 한 번
`migrate`를 실행하세요(스키마 업그레이드 후에도 동일). 브라우저에서 첫 계정을
등록하세요 — 첫 등록 사용자가 관리자가 됩니다.
포트, 키, 세션에는 기본값이 있습니다. 재정의가 필요할 때만 `.env.example`을 참고하세요.

그다음 콘솔에서 **프로바이더**(드라이버 + Base URL + 키), **업스트림 모델**,
가격이 있는 **플랫폼 모델**을 만들고 계정에 잔액을 부여합니다
(지갑 조정 또는 기프트 코드). 호출용 `sk-…` 키를 만든 뒤 호출하세요:

```bash
curl http://127.0.0.1:2017/v1/chat/completions \
  -H "Authorization: Bearer sk-…" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "my-model",
    "messages": [{ "role": "user", "content": "Hello!" }]
  }'
```

## 설정

서버가 읽는 모든 키는 [`.env.example`](.env.example)에 설명되어 있습니다.
우선순위: 명령줄 인자 > 환경 변수 > 설정 파일 > 기본값.
독립 바이너리는 `--db`, `--config`, `--bind`, `--port`, `--public-base-url`, `--console-base-url`,
`--trusted-proxy`를 지원합니다. `hermes-router migrate`는 기존 데이터베이스를 위한
일회성 schema 마이그레이션입니다. 전체 참조는
[docs/CONFIGURATION.md](docs/CONFIGURATION.md)를 보세요.

내장 `hermes-web`은 `VITE_API_BASE_URL`을 비워 동일 출처를 사용합니다. 0.0.4 분리 빌드는 게이트웨이 출처 하나를 설정합니다.
`HERMES_ROUTER_CORS_ALLOWED_ORIGINS`는 콘솔 출처를 쉼표로 구분해 정확히 일치시킵니다(사전 요청 캐시 600초).
`HERMES_ROUTER_CONSOLE_BASE_URL`은 OAuth 및 결제 후 복귀 주소이며 CORS를 활성화하지 않습니다.

**개발 버전 전용:** 동일 배포의 신뢰할 수 있는 출처를 쉼표로 구분해 나열하고 순서대로 익명 `/ready` 검사를 합니다.
사용자는 주소를 바꿀 수 없으며 장애 시 안전한 읽기만 재시도하고 쓰기는 다시 보내지 않습니다.
JWT 인증 SSE 목록 알림, 라우팅 관리 탭 6개, 공개 `/models`의 수동 카드·표 전환도 개발 버전 기능입니다.

## 프로젝트 패밀리

| 저장소 | 역할 |
|---|---|
| [hermes-router](https://github.com/lioisme/hermes-router) | 게이트웨이 호스트: 애플리케이션 도메인, API, 콘솔 내장, 배포. |
| [hermes-core](https://github.com/lioisme/hermes-core) | 재사용 가능한 Rust 인프라: 라우팅, 가격 계산, 사용량, 프로토콜 어댑터, 드라이버 계약. |
| [hermes-driver](https://github.com/lioisme/hermes-driver) | 공개 공급자 드라이버: 벤더 통합을 하나의 번들로 제공. |
| [hermes-web](https://github.com/lioisme/hermes-web) | 웹 콘솔: 게이트웨이에 내장하거나 정적 호스팅할 수 있는 Vue 3 앱. |

## 문서

- [문서 색인](docs/README.md)
- [아키텍처](docs/ARCHITECTURE.md) · [코어 경계](docs/CORE_BOUNDARY.md)
- [API](docs/API.md) · [설정](docs/CONFIGURATION.md)
- [드라이버](docs/DRIVERS.md) · [라우팅](docs/ROUTING.md) · [과금](docs/BILLING.md)
- [마케팅](docs/MARKETING.md) · [데이터](docs/DATA.md)
- [자격 증명](docs/CREDENTIALS.md) · [프로토콜](docs/PROTOCOLS.md)
- [운영](docs/OPERATIONS.md) · [개발](docs/DEVELOPMENT.md)
- [웹 콘솔](https://github.com/lioisme/hermes-web) · [용어](docs/TERMS.md)
- [변경 로그](CHANGELOG.md) · [기여 가이드](CONTRIBUTING.md) · [보안 정책](SECURITY.md)

## 커뮤니티

[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)
[![Issues](https://img.shields.io/badge/issues-GitHub-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router/issues)

## 라이선스

[GNU Affero General Public License v3.0 only](LICENSE)(AGPL-3.0-only)로
라이선스됩니다. 네트워크 사용자는 [hermes-router](https://github.com/lioisme/hermes-router), [hermes-core](https://github.com/lioisme/hermes-core), [hermes-driver](https://github.com/lioisme/hermes-driver) 저장소에서 대응 소스 코드를 얻을 수 있습니다.
