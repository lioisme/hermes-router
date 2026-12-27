# Guardrails

Guardrails are reusable, provider-neutral LLM safety policies. The policy
library is managed by administrators; each provider instance selects the
policies it requires. There is no global on/off switch. A provider with no
selected policies explicitly runs without guardrails.

## Model

- **Risk categories** cover violent harm, terrorism and extremism, war crimes
  and crimes against humanity, sexual exploitation (including child sexual
  abuse material), hate and harassment, self-harm, fraud and illegal activity,
  political manipulation, privacy/confidential data, prompt injection and
  jailbreaks, system-prompt exfiltration, data exfiltration, tool abuse,
  distillation/model extraction and malicious code.
- **Severity** is `low`, `medium`, `high` or `critical`. Rules set a minimum
  severity threshold.
- **Stage** is `input` or `output`. Rules may apply to either or both.
- **Action** is `audit` (record metadata) or `block` (refuse). Content is never
  silently rewritten.
- A **policy** combines rules; a **provider instance** selects one or more
  policies. Effective evaluation is the union of selected policies and the
  strictest action wins (`block` over `audit`).

## Built-in policies

Built-in policies are immutable seeds; administrators can duplicate them into
custom policies:

| Key | Purpose |
|---|---|
| `core-safety` | Baseline harmful, illegal and agent-safety policy |
| `strict-compliance` | Strict block rules across all risk categories |
| `minor-protection` | Child safety and minor protection |
| `developer-assistant` | Prompt injection, exfiltration, tool abuse, distillation and malicious code |
| `monitor-only` | Audit all selected categories without blocking |

Policy configuration is validated and compiled against the pure-Rust
`hermes-core-guardrail` crate. Built-in categories and patterns are
deterministic and run offline; a pluggable model-classifier port is available
for host-injected classifiers.

## Enforcement

For an inference request, the gateway resolves the policies selected by the
provider instances reachable from the platform model and evaluates the request
text at the `input` stage before an upstream call. An input block returns a
protocol-native refusal without an upstream call or caller charge. Findings are logged as
metadata (category, severity, action, rule id), never as evaluated text.
Invalid stored policy fails closed. Non-streaming responses and buffered
streaming responses are evaluated at the `output` stage before delivery; when
output policies are selected, the upstream stream is buffered so no partial
violating content reaches the caller. Tool-call arguments and tool results are
included in the evaluated content.

The current generation covers text/tool content; binary media payloads are not
semantically inspected and are not represented as covered by rule detectors.
The engine is a policy-enforcement layer, not a fact-checking service, tool
authorization system or security boundary against determined adversaries.

## Administration

Admin endpoints live under `/api/v1/admin/guardrail-policies` (list, create,
get, update, delete, duplicate). Built-in policies cannot be edited or deleted;
a policy bound to a provider instance cannot be deleted until unbound. Provider
instances bind policies through `guardrail_policy_ids` on their create/update
API and console form.
