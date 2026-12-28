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

Policies are evaluated **per candidate provider instance** while the platform
model walks its route policy. There is no reachable-instance union and no
pre-route global gate: an instance with no bound policy performs no evaluation,
no buffering and writes no guardrail event. A hit is a route-level
`Requirements` refusal by that upstream candidate; the platform model advances
to the next candidate. If every candidate refuses, the client receives the
gateway availability error `503 no_available_upstream`, never a content-policy
refusal of the caller's Agent.

The `input` stage runs before that candidate's upstream call. `block` refuses
the candidate without an upstream request or caller charge; `audit` records the
finding and continues. Invalid stored policy config fails closed only for that
instance. The `output` stage runs before the candidate's response is committed:
non-streaming responses and streams with output rules are buffered completely
before evaluation, so a blocked output is another candidate `Requirements`
refusal (eligible for failover) and no partial violating content, success
record or caller charge leaks out. Candidates without output rules stream
through without buffering. An `audit` action still records metadata and
delivers the response.

Findings are written to the append-only `guardrail_events` table with request
id, candidate attempt, provider instance/upstream model snapshots, stage,
action/outcome, policy id/revision, rule/category/severity metadata, elapsed
time and UTC timestamp. Prompt/response text, tool arguments and secrets are
never stored. Administrators query `/api/v1/admin/guardrail-logs`, inspect an
event, or replay a request timeline (guardrail events plus routing decisions)
from the guardrail console page. Replay reconstructs the recorded decision
chain; it does not re-evaluate original content. The log API exposes no update
or delete operations.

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
