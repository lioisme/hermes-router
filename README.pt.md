<div align="center">

<img src="icon.svg" alt="Hermes Router" width="96" />

# Hermes Router

**Um gateway de IA multi-fornecedor, compatível com OpenAI e auto-alojado — um único binário Rust.**

[![GitHub](https://img.shields.io/badge/GitHub-lioisme%2Fhermes--router-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router)
[![Release](https://img.shields.io/badge/release-v0.0.4-2ea44f?style=flat)](https://github.com/lioisme/hermes-router/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-2496ed?style=flat&logo=docker&logoColor=white)](https://github.com/lioisme/hermes-router/pkgs/container/hermes-router)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-2ea44f?style=flat&logo=opensourceinitiative&logoColor=white)](#license)
[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)

[![QQ Group](https://img.shields.io/badge/QQ-469178665-12B7F5?style=flat&logo=tencentqq&logoColor=white)](https://qm.qq.com/q/4nVsqngg1y)
[![Telegram](https://img.shields.io/badge/Telegram-Join-26A5E4?style=flat&logo=telegram&logoColor=white)](https://t.me/+yLS1NDNlAbVmMThl)

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Português](README.pt.md)

</div>

> **Aviso sobre o nome** — O Hermes Router é um gateway de IA auto-alojado e
> independente. Não tem afiliação, aprovação ou ligação ao Hermes Agent nem a
> qualquer outro produto ou projeto que use o nome “Hermes”. A coincidência de
> nome é acidental.

## Porquê o Hermes Router

Os fornecedores de IA têm APIs, quotas e modelos de faturação incompatíveis. O
Hermes Router coloca **um único endpoint compatível com OpenAI** à frente deles —
com faturação por carteira, chaves por utilizador, políticas de encaminhamento e
uma consola web — e é distribuído como **um único binário Rust** com a consola
incorporada.

- **Um binário** — Rust + rustls + SQLite integrado. As compilações Linux são musl
  estáticas; as compilações Android incluem `libc++_shared.so`. Corre em Linux,
  Windows, macOS e Android, incluindo um módulo Magisk.
- **Proxy transparente** — parâmetros desconhecidos (controlos de raciocínio,
  opções privadas do fornecedor, `top_k`, …) passam intactos; corpos do mesmo
  protocolo são retransmitidos sem re-codificação.
- **Faturação imposta** — cada chamada de inferência passa por um único invoker que
  verifica o saldo, encaminha, chama, mede e registra. Não pode ser contornado.
- **Feito para operadores** — `/metrics`, registos estruturados com request ID,
  configuração em runtime, segurança de escritor único SQLite e um comando de
  migração de schema offline para instalações existentes.

## Capturas de ecrã

| Visão de utilização | Faturação |
|---|---|
| ![Visão de utilização](docs/assets/usage.png) | ![Faturação](docs/assets/billing.png) |

| Observação de mercado |
|---|
| ![Observação de mercado](docs/assets/rankings.png) |

## Funcionalidades

- **5 drivers próprios** — anthropic, custom, deepseek, gemini e openai. Quatro
  adaptadores de protocolo de entrada: OpenAI Chat Completions, OpenAI
  Responses, Anthropic Messages e Gemini. O driver `custom` liga qualquer outro
  endpoint compatível com OpenAI ou Anthropic/Gemini. O bundle público
  `hermes-driver` acrescenta 17 drivers de fornecedores (AgentRouter, Agnes,
  AMD, B.AI, Index-Translate, Cloudflare Workers AI, MiniMax,
  ModelScope, Moonshot, MOSS, NVIDIA NIM, Ollama, OpenCode, OpenRouter,
  SenseNova, Xiaomi e Z.AI), pelo que um único binário serve todos.
- **Modelos e encaminhamento** — modelos de plataforma encaminham para modelos
  upstream entre fornecedores com duas políticas de encaminhamento (`ordered`,
  `weighted`); cada fornecedor escolhe uma política de credenciais (`rotate`,
  `ordered`, `weighted`) com agendamento por prioridade, peso e posição.
- **Proxy de saída** — HTTP(S), SOCKS5/SOCKS5H ou `vless://` (destinos TCP,
  RAW/TCP ou WebSocket). REALITY requer `sni` e `pbk`, sem `pqv`. Vision exige
  RAW/TCP com TLS 1.3 ou REALITY. O URL é cifrado e mascarado nas listas.
- **Capacidade esgotada** — marca temporariamente a rota como ocupada, sem
  entrar na taxa de erros do canal nem abrir o circuito de todo o canal.
- **Failover por pedido** — uma tentativa falhada avança para o próximo
  candidato no mesmo pedido quando a responsabilidade da falha o permite; as
  falhas classificadas alimentam estado de cooldown local ao processo e limitado
  (limpo no reinício e reiniciável por administrador). A disponibilidade
  durável é controlada pelo interruptor de ativação da credencial.
- **Chaves API por utilizador** — chaves `sk-…` com ativar/desativar/apagar,
  revelação self-service e limite configurável de chaves.
- **Análise de utilização e faturação** — registos de chamadas, resumos, relatórios
  diários e séries temporais, com fuso horário, atribuição por chave e contagem de
  tokens em cache.
- **Economia de carteira** — saldo em micro-USD, carregamentos através de
  fornecedores de pagamento, códigos de presente, levantamentos, convites e
  atividades de recompensa.
- **Sessões revogáveis** — tokens JWT de acesso + refresh validados contra a
  base de dados em cada pedido, sem cache entre pedidos; as sessões são linhas
  revogáveis e o logout forçado incrementa `token_version` (todas as sessões são
  revogadas).
- **Consola web** — Vue 3 + shadcn-vue, claro/escuro, cinco idiomas, incorporada no
  binário. As áreas de administração cobrem fornecedores, modelos, encaminhamento,
  utilização, pagamentos, correio, anúncios, OAuth e regras de identificação.

## Instalação

### Docker (recomendado)

```bash
docker volume create hermes-router-data
# Criação única da base de dados (o servidor nunca migra em tempo de execução):
docker run --rm -v hermes-router-data:/data ghcr.io/lioisme/hermes-router:latest migrate
docker run -d --name hermes-router \
  -p 127.0.0.1:2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

Não são necessárias variáveis de ambiente. A chave mestra e a chave JWT são
geradas automaticamente dentro do volume de dados; a base de dados tem de ser
criada uma vez com o comando `migrate` antes do primeiro arranque.
Multi-arquitetura: `linux/amd64` e `linux/arm64`.

### Binários de lançamento

Descarregue o arquivo da sua plataforma em
[Releases](https://github.com/lioisme/hermes-router/releases). São publicados oito
alvos: Linux / Windows / macOS / Android × amd64 / arm64. As compilações Linux são
binários musl estáticos.

```bash
tar xzf hermes-router-server-linux-amd64.tar.gz
cd hermes-router-server-linux-amd64
./hermes-router migrate
./hermes-router --bind 127.0.0.1 --port 2017
```

Os arquivos Android incluem `libc++_shared.so`; execute
`LD_LIBRARY_PATH=. ./hermes-router migrate && LD_LIBRARY_PATH=. ./hermes-router --port 2017` nesses casos.

### Módulo Magisk (Android)

Instale `hermes-router-magisk-arm64-v8a.zip` (ou `x86_64`) na aplicação Magisk e
reinicie. O gateway arranca no boot e escreve registos em
`/data/adb/hermes-router/server.log`; as definições opcionais ficam em
`/data/adb/hermes-router/config.env` (criado no primeiro arranque com valores
predefinidos). Após o boot, execute
`/data/adb/modules/hermes-router/verify.sh` para verificar `/ready` e imprimir o
fim do registo.

### Compilar a partir do código-fonte

> Compile o frontend **antes** de qualquer comando Cargo: a consola é incorporada
> em tempo de compilação e a compilação falha sem ela.
>
> Mantenha `hermes-router`, `hermes-core`, `hermes-driver` e `hermes-web` como
> diretórios irmãos. As revisões estão fixadas em `.github/`.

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
# binário: target/release/hermes-router
```

## Início rápido

```bash
./hermes-router migrate --db hermes-router.db   # criação única da base de dados
./hermes-router --db hermes-router.db --bind 127.0.0.1  # http://127.0.0.1:2017
```

Use `/health` para verificar se o processo está ativo. Antes de aceitar tráfego, exija sucesso HTTP e `ready: true` no JSON de `/ready`. A inferência usa `/v1` e `/v1beta`; a conta e a administração usam `/api/v1` e `/api/v1/admin`.

O servidor nunca cria nem migra a base de dados em tempo de execução; execute
`migrate` uma vez (e após atualizações de esquema). Registe a primeira conta no
browser — o primeiro utilizador registado torna-se administrador. Tudo o resto
(portas, chaves, sessões) tem valores predefinidos funcionais; consulte
`.env.example` apenas quando precisar de os substituir.

Depois abra a consola e crie um **fornecedor** (driver + base URL + chave), um
**modelo upstream**, um **modelo de plataforma** com preços, e credite a conta
(ajuste de carteira ou código de presente). Crie uma chave `sk-…` para o chamador e
execute:

```bash
curl http://127.0.0.1:2017/v1/chat/completions \
  -H "Authorization: Bearer sk-…" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "my-model",
    "messages": [{ "role": "user", "content": "Hello!" }]
  }'
```

## Configuração

Todas as chaves lidas pelo servidor estão documentadas em
[`.env.example`](.env.example). Precedência: argumentos CLI > variáveis de
ambiente > ficheiro de configuração > predefinições. O binário autónomo aceita
`--db`, `--config`, `--bind`, `--port`, `--public-base-url`, `--console-base-url` e `--trusted-proxy`;
`hermes-router migrate` executa a migração de schema única para bases de dados
existentes. Consulte [docs/CONFIGURATION.md](docs/CONFIGURATION.md) para a
referência completa.

Na consola integrada, deixe `VITE_API_BASE_URL` por definir para usar a mesma
origem. Na compilação separada 0.0.4 indique uma origem do gateway.
`HERMES_ROUTER_CORS_ALLOWED_ORIGINS` aceita origens exatas da consola separadas
por vírgulas (preflight de 600 s). `HERMES_ROUTER_CONSOLE_BASE_URL` define o
regresso após OAuth e pagamentos, não o CORS.

**Apenas em desenvolvimento:** indique por ordem, separadas por vírgulas, origens
de confiança da mesma implementação. A consola verifica `/ready` anonimamente.
O utilizador não pode alterar o endereço. Em caso de falha só se repetem leituras
seguras, nunca escritas. Há também avisos SSE de listas com JWT, seis separadores
de gestão de encaminhamento e alternância manual entre cartões e tabela em `/models`.

## Família do projeto

| Repositório | Papel |
|---|---|
| [hermes-router](https://github.com/lioisme/hermes-router) | Anfitrião do gateway: domínios de aplicação, API, incorporação da consola, implantação. |
| [hermes-core](https://github.com/lioisme/hermes-core) | Infraestrutura Rust reutilizável: encaminhamento, preços, utilização, adaptadores de protocolo e contratos de drivers. |
| [hermes-driver](https://github.com/lioisme/hermes-driver) | Drivers públicos de provedores: integrações de fornecedores em um único bundle. |
| [hermes-web](https://github.com/lioisme/hermes-web) | Consola web: aplicação Vue 3 incorporada pelo gateway ou alojada estaticamente. |

## Documentação

- [Índice da documentação](docs/README.md)
- [Arquitetura](docs/ARCHITECTURE.md) · [Fronteira do core](docs/CORE_BOUNDARY.md)
- [API](docs/API.md) · [Configuração](docs/CONFIGURATION.md)
- [Drivers](docs/DRIVERS.md) · [Encaminhamento](docs/ROUTING.md) · [Faturação](docs/BILLING.md)
- [Marketing](docs/MARKETING.md) · [Dados](docs/DATA.md)
- [Credenciais](docs/CREDENTIALS.md) · [Protocolos](docs/PROTOCOLS.md)
- [Operações](docs/OPERATIONS.md) · [Desenvolvimento](docs/DEVELOPMENT.md)
- [Consola web](https://github.com/lioisme/hermes-web) · [Terminologia](docs/TERMS.md)
- [Registo de alterações](CHANGELOG.md) · [Contribuir](CONTRIBUTING.md) · [Política de segurança](SECURITY.md)

## Comunidade

[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)
[![Issues](https://img.shields.io/badge/issues-GitHub-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router/issues)

## Licença

Licenciado sob a [GNU Affero General Public License v3.0 only](LICENSE)
(AGPL-3.0-only). Os utilizadores de rede podem obter o código-fonte
correspondente nos repositórios [hermes-router](https://github.com/lioisme/hermes-router) e [hermes-core](https://github.com/lioisme/hermes-core) e
[hermes-driver](https://github.com/lioisme/hermes-driver).
