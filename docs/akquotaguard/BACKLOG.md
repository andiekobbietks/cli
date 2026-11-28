# AKQuotaGuard delivery backlog

This backlog is deliberately risk-ordered. A checked item means code exists; it does
not mean the item is validated or production-ready. Do not close validation items
until a CI run or reproducible test result is linked.

## P0 — required before calling the local ledger production-ready

| Item | Current state | Exit evidence |
|---|---|---|
| Linux/macOS/Windows workspace tests | CI matrix configured; no successful run evidenced for current head | All three matrix jobs pass on the same commit |
| Formatting and Clippy | Workflow configured; no successful run evidenced for current head | `cargo fmt --all -- --check` and `cargo clippy --workspace -- -D warnings` pass |
| Separate-process lock contention | Thread-level concurrency test exists; no subprocess test | Two independent processes contend on one ledger; accepted reservations never exceed limit |
| Interrupted write / restart | Unterminated complete JSON event recovery test exists | Process-kill test covers partial event bytes and complete event missing delimiter; recovery policy is explicit |
| Filesystem failure semantics | I/O errors propagate; disk-full and permission-denied are not fault-injected | Tests or documented platform-specific limits prove no false successful reservation |
| Durability boundary | Event file is sync'd; parent directory entry durability on first creation is not established | Document and test supported durability guarantees, including directory sync where supported |
| Lock lifecycle | Stale locks intentionally fail closed | Operator recovery procedure documented and tested; no unsafe automatic stale-lock deletion |
| Review | All four current inline review threads are resolved; CodeRabbit status check is successful on the current head | Recheck after the final code/documentation commit; no unresolved actionable comments |

## P1 — required before automatic HTTP enforcement

| Item | Current state | Exit evidence |
|---|---|---|
| Shared HTTP executor integration | Not implemented | Every relevant request passes pre-dispatch quota gate; tests prove denied requests never reach transport |
| Quota dimensions and costs | Caller-supplied bucket/cost only | Versioned API-method cost registry with source/date and unknown-cost fail-closed policy |
| Reservation lifecycle | Manual CLI reserve/commit/release | Executor reserves before dispatch; commits conservatively when dispatch may have occurred; releases only when definitely not sent |
| Retries and 429 | Existing retry behaviour unchanged | Tests cover Retry-After, bounded jitter/backoff, retry caps, quota errors vs permission 403, and no unsafe replay of non-idempotent writes |
| Pagination and batching | Not integrated | Every actual HTTP attempt/page is accounted for according to documented API cost semantics |
| Cross-client quota sharing | Local ledger only | Clearly scoped project/user buckets and an explicit shared-store design; local ledger must not imply global visibility |
| Configuration | Per-command hard limit; no persisted administrator policy | Validated versioned policy file, safe defaults, migration and precedence rules |
| Audit export | AgentSON v1.2 mapping documented; exporter not implemented | Stable correlated event mapping with no secrets or personal content; canonical schema and repository validator pass |
| Agent Session Insights bridge | Reuse boundaries documented; no native AgentSON importer exists in the inspected tool | Explicit importer/manifest adapter, frozen source hashes, coverage reporting and deterministic reconciliation tests; analytics remains optional and cannot influence enforcement |

## P2 — operational hardening after P0/P1

| Item | Current state | Exit evidence |
|---|---|---|
| Ledger retention/compaction | Append-only, no compaction | Crash-safe snapshot/rotation design and replay-equivalence tests |
| Observability | Local status command only | Usage source, estimation confidence, denial reason and reconciliation drift are visible |
| Operator recovery tooling | Manual inspection | Read-only verify/diagnose command and documented backup/restore process |
| Performance | Full ledger replay for operations | Benchmarks at realistic ledger sizes; compaction only if measurements justify it |
| Gherkin automation | Feature files are specifications only | Add a runner only if it provides value over Rust integration tests; otherwise maintain traceability without claiming executable Gherkin |
| External quota reconciliation | Not implemented | Compare local estimates with authoritative Google quota telemetry where available; surface unknowns and drift |
| Accountability evidence | Gherkin specification added; no exporter/validator pipeline | Correlation lifecycle tests, unknown-outcome semantics, privacy redaction, AgentSON v1.2 validation and independent offline report reconciliation |

## Explicitly out of scope for this release

- Guaranteeing Google's quota will never be exceeded. Other applications, users, and projects may consume shared quota outside this process.
- Treating local ledger totals as Google's authoritative quota counters.
- Automatic deletion of stale locks.
- SQLite migration before equivalent locking, crash, portability, and migration tests exist.
- Claiming production readiness based solely on authored tests, resolved review threads, or a green CodeRabbit status.

## Release labels

- **Foundation preview:** local policy, ledger and explicit CLI commands; ordinary HTTP calls remain unguarded.
- **Local-ledger production candidate:** all P0 evidence passes and operational limitations are published.
- **HTTP-enforced candidate:** P1 executor integration and its end-to-end tests pass.
- **Production-ready:** security, reliability, platform, operational, review and release evidence is complete for a precisely stated deployment scope.

## Current release decision

The current PR is a **foundation preview**, not production-ready. The inspected Agent Session Insights fork is an evidence/reporting tool, not a native AgentSON importer or Google quota meter; its direct bridge remains backlog work. Keep it draft until the P0 exit evidence is attached. HTTP enforcement is a separate milestone and must not be implied by the local-ledger release.
