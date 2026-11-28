# AgentSON and Agent Session Insights integration

This document records reuse boundaries for AKQuotaGuard. It does not change AgentSON v1.2 or the Agent Session Insights project.

## AgentSON: portable audit and handoff record

AgentSON v1.2 already provides a canonical JSONL session format, provenance metadata, correlation IDs, and the `system-event` and `action` primitives. Use those existing primitives to represent quota-governance activity; do not add a new primitive or redefine existing fields without a separately accepted ADR and schema migration plan.

Suggested mapping:

| AKQuotaGuard concept | AgentSON representation | Notes |
|---|---|---|
| Request admitted/denied | `system-event` | Record policy decision, not secret request data. |
| API invocation | `action` | Tool name can identify provider/service/method; use a correlation ID. |
| API response / quota signal | `observation` or `system-event` | Preserve server-reported vs locally inferred provenance. |
| Agent approval handoff | `handoff` | Record from/to/conch and a short reason; no OAuth secrets. |
| Guard configuration snapshot | session metadata / manifest | Include policy version and policy digest, not secret config values. |

Candidate event attributes belong in the event's supported extension/metadata surface only after checking the complete v1.2 ontology and validator. They must not be added as arbitrary top-level fields that current validators reject.

A quota event should be minimal and privacy-preserving. Candidate values include:

- provider: `google-workspace`
- service and method (e.g. `drive.files.list`)
- project fingerprint, not raw project ID by default
- policy key and policy version
- decision: allow/warn/require_approval/deny
- observed HTTP status and sanitised Google error reason
- retry attempt, delay, and whether the delay came from `Retry-After`
- request identity/correlation ID
- evidence class: server_reported/locally_observed/configured/estimated/unknown

Do not put OAuth tokens, email addresses, message subjects, document titles, file contents, raw API request bodies, or raw response bodies into the portable trace.

AgentSON's main contribution is not a quota counter. It is a durable, portable explanation of what the agent attempted, what policy decided, what the API returned, what evidence supports the record, and what happened next. That is useful for debugging, reproducibility, cross-harness handoff, and later audit.

## Agent Session Insights: accounting and evidence discipline

The inspected `agent-session-insights` repository contains reusable ideas, not a Google API quota implementation:

- deterministic accounting separate from qualitative agent annotation;
- explicit request identities and per-turn attribution;
- source snapshots with SHA-256 hashes;
- immutable pricing-card snapshots and hashes;
- Decimal arithmetic for money;
- unknown values remain null rather than being silently converted to zero;
- bounded min/max estimates when cache counters are missing;
- clear distinction between observed usage, inferred values, and retail API-equivalent estimates;
- coverage warnings when source records are incomplete.

Reuse these principles for quota reporting. Do not reuse its token pricing model as a Google API quota model. Token usage and API quota units are different measures.

For AKQuotaGuard, a usage report should show:
- observed request count by service/method and time window;
- server-reported throttling signals;
- configured local budget and observed local consumption;
- coverage limitations (e.g. other clients are invisible);
- unknown or unpriced operations;
- policy snapshot hash and ledger integrity status.

A local request count is not a guaranteed Google quota remainder. Missing response telemetry is not zero usage.

## Separation of responsibilities

- **AKQuotaGuard** decides whether a proposed operation is allowed under local policy and observes the API result.
- **AgentSON** serialises the operational history in a portable, vendor-neutral format.
- **Agent Session Insights-style analytics** aggregates measured events, attributes them to sessions/turns where evidence permits, and renders reports.
- **Google Cloud** remains authoritative for provider-enforced quota and billing state.

The three components should communicate through documented versioned interfaces, not shared private database tables.
