# AKQuotaGuard foundation

Status: deterministic policy engine, JSONL ledger prototype, and explicit local ledger CLI commands implemented. This is a foundation preview, not production-ready. Ordinary Google API request execution remains unchanged; automatic enforcement is not enabled.

See [the prioritized delivery backlog](BACKLOG.md), [acceptance specifications](acceptance/README.md), and [ledger crash model](LEDGER.md) for release gates and outstanding work.

AKQuotaGuard is a quota-governance layer for Google Workspace API clients. It must remain useful with the community `gws` CLI, Google's supported `gwscli`, direct API clients, and future agent runtimes. It must not assume that a local counter is Google's authoritative quota meter.

## Existing behaviour discovered in this fork

The upstream `google-workspace` crate already centralises HTTP execution in `crates/google-workspace/src/client.rs`:

- `send_with_retry` retries HTTP 429 and transient connect/timeout errors.
- It honours numeric `Retry-After` values and otherwise uses exponential delays (1, 2, 4 seconds), capped at 60 seconds.
- It makes a final request after the retry loop.
- It does not currently implement a persistent cross-process request ledger, configurable local budgets, preflight approvals, or a comprehensive Google quota-reason classifier.
- The current retry helper is a useful integration point, but should not be replaced with a second competing retry loop.

Before changing request semantics, inspect the current implementation and its tests. In particular, ensure a retry cannot duplicate a non-idempotent write. Retry eligibility must account for HTTP method, request replayability, and API idempotency guarantees.

## Goals

1. Give a human or agent an understandable estimate of remaining locally observed request budget.
2. Warn and optionally block before a configured local budget is exhausted.
3. Honour server throttling signals, including `Retry-After`, without retry storms.
4. Attribute usage to the best-known project, service, method, principal, and time window.
5. Preserve a machine-readable, privacy-conscious audit record.
6. Work independently of a particular Workspace CLI or model provider.
7. Be explicit about uncertainty and about activity outside the guarded process.

## Non-goals

- Increasing or bypassing Google-enforced quotas.
- Claiming exact remaining quota when Google does not expose it.
- Replacing Google Cloud quota dashboards or server-side enforcement.
- Treating token spend, subscription allowance, API request quota, and billing as one metric.
- Capturing email bodies, document content, OAuth tokens, or raw request payloads for quota accounting.

## Proposed layers

### 1. Policy and quota catalogue

A versioned local policy maps a quota key to an operator-configured ceiling and window. A key should be as specific as the available evidence permits:

`provider / project-fingerprint / service / method / principal-scope / window`

Store configured ceilings separately from Google-published limits. Each value records its source, retrieval date, effective date, and confidence. Never silently copy a published quota into a local hard limit.

### 2. Request gate

Before dispatch, estimate the request's quota cost and ask the policy engine for one of:

- `allow`
- `warn`
- `require_approval`
- `deny`

A request with unknown cost must remain unknown; do not assume one request always equals one quota unit. Batch methods and APIs with per-user, per-project, or per-minute dimensions need explicit cost rules.

### 3. Response observer

After dispatch, record the HTTP status, elapsed time, retry count, selected response headers, and a sanitised Google error reason. Parse structured Google error reasons such as `rateLimitExceeded`, `userRateLimitExceeded`, and `quotaExceeded` when present. Preserve the original response for the caller.

Do not infer quota exhaustion from every 403. Authentication, permission, API-disabled, and policy errors are different failure classes.

### 4. Local ledger

The current prototype is an append-only, versioned JSONL event ledger guarded by an atomic create-new lock file. It fails closed on a stale lock or corrupt history. See `LEDGER.md` for its crash model and limitations. SQLite remains a candidate for a mature backend after transaction, locking, retention, migration, and cross-platform tests.

The ledger stores metadata only. Project identifiers should be represented by a stable local fingerprint unless the user explicitly opts into retaining the raw identifier. Never store access tokens, refresh tokens, email/document content, or request bodies.

### 5. Agent interface

Expose read-only tools first:

- `quota.status`: current configured limits, observed use, uncertainty, and last server signal.
- `quota.preflight`: evaluate a proposed operation without executing it.
- `quota.explain`: explain which rule would warn or block.
- `quota.history`: inspect local usage events.

Execution approval is a separate capability. An agent must not be able to weaken policy or change hard limits merely by requesting it. Policy changes require explicit user or administrator authority.

## Safety defaults

- Default to observe-only until a user configures a hard local budget.
- Warn at configurable thresholds (suggested initial defaults: 70%, 85%, 95%).
- A configured hard budget blocks new requests when the local ledger says the budget is exhausted.
- If a hard-budget ledger is unavailable or corrupt, fail closed for the affected quota key and explain why.
- If no hard budget is configured, ledger failure must not silently claim protection; report degraded observability.
- Apply bounded exponential backoff with jitter and honour valid server `Retry-After` values.
- Never retry a write unless the request is safely replayable or the API's idempotency semantics are known.
- Use a shared limiter across concurrent tasks to avoid a thundering herd.
- Make cancellation interrupt waits promptly.
- Do not log credentials or sensitive request/response content.

## Measurement truth model

Every displayed number must be labelled as one of:

- **Server-reported**: directly supplied by a documented Google response/header/dashboard.
- **Locally observed**: counted by this guarded client only.
- **Configured**: a ceiling chosen by the operator.
- **Estimated**: derived from a documented cost model.
- **Unknown**: evidence is insufficient.

A local ledger cannot see other applications, other devices, other users, or requests made outside this client. Therefore it cannot guarantee the true remaining Google project quota. Google Cloud quota dashboards and API responses remain authoritative.

## Implemented slice

The policy slice is in `crates/google-workspace/src/quota_policy.rs`, exported by the `google-workspace` crate. It provides a deterministic, side-effect-free policy evaluator with:

- configurable warning thresholds (defaults: 70%, 85%, 95%);
- an optional approval threshold (default: 95%);
- an optional local hard limit;
- projected-usage evaluation with checked arithmetic, overflow denial, and conservative percentage rounding;
- explicit unknown request-cost handling, including fail-closed behaviour under a hard limit;
- fail-closed behaviour when usage is unknown but a hard limit is configured;
- explicit invalid-policy and invalid-snapshot denials.

Twelve policy unit tests cover decision boundaries and arithmetic edge cases. The ledger tests cover reservation lifecycle, hard-limit accounting and overflow, in-process concurrent reservations, reopen behaviour, stale locks, corruption, duplicate resolution, JSONL delimiter recovery, and Unix-only private-file permissions. The CLI parser/help handling has focused unit tests. Gherkin files are specification-only and are not counted as executed acceptance tests. Tests have been authored but have **not yet been executed** in this GitHub-connected editing session. The ledger does not estimate Google quota units, emit AgentSON events, or alter HTTP retries.

## Integration sequence

1. [x] Add a pure policy model and deterministic unit tests; no HTTP behaviour changes.
2. Add a request/response observation interface at the existing shared client boundary.
3. [x] Add a durable JSONL ledger prototype with reservation/commit/release semantics; cross-platform process-concurrency validation remains outstanding.
4. [x] Add explicit local status, preflight, and reservation lifecycle CLI commands; interactive approval tooling remains planned.
5. Add optional enforcement, with explicit configuration and approval semantics.
6. Add AgentSON export and session analytics as separate adapters.
7. Benchmark and test retry behaviour, concurrent requests, cancellation, clock changes, corrupt ledger, and network failures.

See [BACKLOG.md](BACKLOG.md) for prioritized P0/P1/P2 work and objective exit evidence.

## Acceptance criteria

- A test can simulate 429, 403 quota reasons, 5xx, timeout, and malformed responses without live Google credentials.
- Non-idempotent requests are never automatically replayed without a proven safe condition.
- Parallel callers cannot collectively exceed a configured local hard budget due to a race.
- Ledger corruption is surfaced and never reported as zero usage.
- All usage numbers identify their evidence class and scope.
- The default installation sends no telemetry to a third party.
- Existing CLI output and API behaviour remain unchanged when AKQuotaGuard is disabled.


## Local CLI interface

The fork now exposes local ledger lifecycle commands:

```sh
gws quota status --bucket drive.files.list --window-start 0 --window-end 3600
gws quota preflight --bucket drive.files.list --window-start 0 --window-end 3600 --capacity 100 --cost 1 --hard-limit 100
gws quota reserve --bucket drive.files.list --window-start 0 --window-end 3600 --units 1 --hard-limit 100
gws quota commit --reservation-id <id>
gws quota release --reservation-id <id>
```

The ledger is stored as `quota-ledger.jsonl` in the CLI configuration directory (normally `~/.config/gws`; override with `GOOGLE_WORKSPACE_CLI_CONFIG_DIR`). These commands do not call Google APIs. The status output is explicitly scoped to this local ledger.

This is a manual reservation interface, not automatic request-path enforcement. The CLI requires `--hard-limit` on every reservation to prevent accidental unbounded reservations. That limit is caller-supplied per invocation, not yet a persisted administrator-controlled bucket policy, so callers must keep it consistent. A caller must reserve before work, commit immediately before dispatch, and release only when it knows no request was sent. Do not claim that ordinary `gws drive ...` commands are protected yet.


## Built-in CLI help

The quota command includes terminal help and a roadmap:

- `gws quota --help`, `gws quota -h`, `gws quota help`, or `gws quota /?` prints command syntax.
- `gws quota plan` (also `roadmap` or `info`) prints the feature guide, quick-start sequence, limitations, and planned work. It does not need to open the ledger.
- `gws help`, `gws --help`, `gws -h`, or `gws /?` prints top-level CLI help.

The roadmap labels current features as implemented and future integrations as planned; it does not imply that ordinary API requests are already protected.


### Reservation hard-limit requirement

The CLI's `reserve` command requires `--hard-limit` on every call. This is a per-invocation caller-supplied ceiling, not a persisted policy. The library ledger API retains an optional limit for callers that deliberately need observe-only reservations. A future policy configuration command must persist and protect bucket-level limits before claiming durable administrator policy.
