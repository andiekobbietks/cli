# Accountability and evidence integration

This integration is a separate workstream from quota enforcement. It must not
make a quota decision depend on report generation, an external model, or a
third-party analytics package.

## Components and authority

- **AKQuotaGuard** is the enforcement authority for the configured local budget.
- **Google Workspace** is authoritative for provider-enforced quota and server responses.
- **AgentSON v1.2** is the portable event interchange format for decisions and execution evidence.
- **Agent Session Insights** is an optional offline evidence/reporting tool. The inspected
  fork is `andiekobbietks/agent-session-insights`, a fork of
  `markrussinovich/agent-session-insights`. Its accounting/report pipeline and
  source-hash discipline are useful, but it is not a Google quota meter or an
  AgentSON v1.2 reader today.

Repository references:
- [AgentSON](https://github.com/andiekobbietks/AgentSON)
- [Agent Session Insights fork](https://github.com/andiekobbietks/agent-session-insights)
- [Agent Session Insights upstream](https://github.com/markrussinovich/agent-session-insights)

## What can be reused from Agent Session Insights

The inspected project has deterministic accounting separated from optional
qualitative annotations, immutable source snapshots with SHA-256 hashes,
explicit request identities, Decimal arithmetic for money, unknown values
preserved as unknown, coverage warnings, and report verification.

Reuse those evidence principles. Do not reuse token accounting or model retail
pricing as Google API quota units: they are different dimensions.

The current Agent Session Insights CLI supports Copilot, Claude Code, Codex,
DeepSeek Harness, Cursor exports, and Replit exports. It does **not** currently
document a native AgentSON v1.2 importer. Therefore a direct AgentSON-to-Agent
Session Insights pipeline must not be claimed. The safe integration sequence is:

1. Emit and validate AgentSON v1.2 traces from AKQuotaGuard.
2. Preserve the original trace byte-for-byte and calculate its SHA-256 digest.
3. Build a separate, explicit AgentSON import adapter for Agent Session Insights,
   or a documented neutral manifest adapter after confirming its source contract.
4. Keep imported source identity, line/event IDs, timestamps, and unknown values.
5. Generate an offline report from frozen inputs with qualitative agent annotation
   disabled by default for quota evidence.
6. Reconcile report counts and decisions against the original AgentSON trace.
7. Treat any narrative annotation as commentary, never as authoritative usage.

## Minimum event lifecycle

Each request must have a stable correlation ID shared across these events:

1. `quota.decision`: local policy version/digest, bucket fingerprint, proposed
   cost, usage evidence class, projected total, decision and reason.
2. `quota.reservation`: reservation ID, bucket fingerprint, units and window.
3. `http.dispatch`: method identity, attempt number, page number and dispatch
   timestamp; never include auth headers, raw body, or sensitive query values.
4. `http.response`: status, safe error classification, latency and
   server-reported retry guidance where present.
5. `quota.resolution`: commit/release/unknown outcome and reason.
6. `quota.recovery`: recovery action after restart, linked to the original
   reservation and correlation ID.

A timeout after bytes may have been sent is an **unknown dispatch outcome**.
Do not release its reservation automatically. Conservative accounting takes
priority over undercounting.

## AgentSON v1.2 compatibility constraints

- Use existing v1.2 primitives and only fields/extensions accepted by the
  canonical schema and validator. Do not invent top-level event types or fields.
- Validate every exported session with the AgentSON v1.2 schema and repository
  validators in CI.
- Preserve provenance: server-reported values, local ledger values, configured
  limits, estimates and unknown values must remain distinguishable.
- Do not write OAuth tokens, email addresses, document titles, message content,
  raw request bodies, raw response bodies, or credential-bearing URLs.
- Do not include hidden model reasoning. Audit records describe observable
  operations and decisions, not private chain-of-thought.
- Store a policy digest and schema version, not secret policy material.

## Test and evidence contract

The accountability test suite must prove:

- Every dispatch has exactly one stable correlation identity across decision,
  reservation, response and resolution records.
- Denied requests have a decision event and no dispatch event.
- A dispatched request is never represented as released merely because the
  client timed out or crashed.
- A definitely-not-dispatched request can be released with an explicit reason.
- A 429 response and Retry-After are represented as server evidence, not
  interpreted as proof of remaining quota.
- Missing telemetry remains unknown, not zero.
- Sensitive fields are absent from every event and report fixture.
- Replaying the same frozen source produces the same deterministic accounting.
- The report includes source hashes and coverage gaps.
- Report generation failure cannot change or roll back enforcement decisions.

Agent Session Insights is an optional independent reporting stage. It must run
against a frozen export and its own test suite; it must never be required for the
CLI to dispatch, deny, commit, or recover a request.
