# Protocols and modalities

The gateway speaks four canonical protocols. A driver implements a subset; the
host selects an ingress/egress pair per request.

## Canonical protocols

| Protocol | Ingress example | Egress scaffold |
|---|---|---|
| `openai-completions` | `POST /v1/chat/completions` | `chat/completions` |
| `openai-responses` | `POST /v1/responses` | `responses` |
| `anthropic-messages` | `POST /v1/messages` | `v1/messages` |
| `gemini` | `POST /v1beta/models/{model}:generateContent` | `v1beta/models/{model}:generateContent` |

The table names are the wire contract: they appear in API payloads, driver
manifests and database values and must not be localised or renamed there. The
console never renders a wire name directly; `hermes-web/src/lib/domain/protocolLabels.ts`
maps every wire name in `GATEWAY_WIRES` to its five-language display name
(`OpenAI Chat Completions`, `OpenAI Responses`, `Anthropic Messages`,
`Google Gemini`, `OpenAI Images`, `OpenAI Speech`, `OpenAI Videos`).
`openai-images`, `openai-speech` and `openai-videos` are ingress-only entries
and have no upstream dialect.

The effective protocol set for a route is `driver.protocols ∩ channel.protocols`.
A protocol outside that set is rejected with
`protocol_not_supported_by_model` (503).

## Selection

1. If the ingress protocol is in the effective set, the request is sent natively
   with zero conversion.
2. Otherwise, if `protocol_conversion_enabled` is true (the default), the
   request is converted to the first protocol in the effective set.
3. If conversion is disabled and the ingress protocol is not supported, the call
   fails with a stable unsupported-protocol error.

For same-protocol calls, the original body may be relayed byte-for-byte and the
original upstream envelope preserved. For converted calls, the request is
re-encoded and the response is translated back to the ingress dialect.

## Streaming

- Streaming responses use server-sent events.
- A driver returns a stream handle with the SSE bytes, a usage slot and an
  optional passthrough protocol.
- Same-protocol streams can pass through; converted streams are translated
  frame by frame.
- The gateway stream idle timeout defaults to 120 seconds and is configurable in
  settings.
- Usage from the stream is recorded at completion; a client disconnect settles
  the usage observed so far.

## Tools

All four protocol adapters map tool declarations and tool results:

- OpenAI `tools` / `tool_calls` / `tool_call_id`
- Anthropic `tool_use` / `tool_result`
- Gemini `functionCall` / `functionResponse`
- Responses `tools` / function-call items

Parallel tool calls are passed through when the ingress dialect supports them.
A driver that does not support tools returns an explicit unsupported error
instead of silently dropping the field.

## Multimodal content

Message content is preserved as a rich JSON value. Supported forms include:

- OpenAI-style `image_url` parts, including data URIs.
- Anthropic image blocks.
- Gemini `inlineData` converted to an image data URI on cross-protocol calls.
- Text, file and audio parts where the target protocol can represent them.

Unknown content parts are passed through on native calls and rejected or
preserved according to the target protocol's capabilities on converted calls.

## Other endpoints

| Endpoint | Egress operation |
|---|---|
| `/v1/embeddings` | Embeddings |
| `/v1/images/generations`, `/v1/images/edits` | Image generation/editing |
| `/v1/audio/speech` | Speech synthesis |
| `/v1/audio/transcriptions`, `/v1/audio/translations` | Speech recognition/translation |
| `/v1/rerank` | Reranking |
| `/v1/videos`, `/v1/videos/{id}`, `/v1/videos/{id}/content` | Asynchronous video task lifecycle |
| `/v1/messages/count_tokens` | Anthropic token counting (zero billing) |

The egress operation set is closed. A driver that does not implement an
operation returns an explicit `Unsupported` driver error, surfaced to the client
as `driver_unsupported` (502); the gateway does not fake a response.

## Gemini and Anthropic specifics

- Gemini accepts `x-goog-api-key` and the `?key=` query parameter, matching the
  official SDK. Generate and streaming paths follow the official
  `:generateContent` / `:streamGenerateContent?alt=sse` shapes.
- Anthropic accepts `x-api-key` and `anthropic-version`. `count_tokens` is
  implemented by the Anthropic protocol adapter and does not bill.
- OpenAI Responses and Chat Completions share the OpenAI authentication surface
  (`Authorization: Bearer`).

## Explicit rejection

When a driver cannot represent a request, the error is explicit and stable:

- unknown protocol string → `invalid_protocol` (400)
- protocol outside the effective set → `protocol_not_supported_by_model` (503)
- driver cannot represent the request at runtime → `driver_unsupported` (502)
- missing catalog → `catalog_unsupported`
- missing balance implementation → `balance_unsupported`
- missing multimodal capability → `modality_unsupported` (422)

The client never receives a silently truncated or fabricated result.
