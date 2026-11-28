# AKQuotaGuard ledger prototype

## Why this backend first

The initial durable backend is an append-only JSONL event log. On Unix, the ledger and active lock file are restricted to mode `0600`. It avoids adding a native SQLite dependency before the project has verified dependency policy, lockfile changes, and Windows/macOS/Linux builds. The API is intentionally small so a SQLite implementation can later satisfy the same reservation semantics.

This is a prototype, not yet a production-ready database replacement.

## Event model

Each line is a versioned event containing only:
- schema version;
- event kind (reserved, committed, released);
- local reservation identifier;
- caller-provided quota bucket key;
- quota window start and end;
- quota units;
- event timestamp.

Do not put OAuth tokens, email addresses, document names, request bodies, or raw project identifiers in bucket keys. Use a stable local fingerprint or a deliberately non-sensitive scope label.

## Reservation lifecycle

1. reserve acquires an exclusive create-new lock file.
2. It replays the ledger and totals committed units plus outstanding reservations for the same bucket and window.
3. It checks the optional configured hard limit and appends a reserved event.
4. The caller invokes commit immediately before dispatch. This moves units from reserved to locally used.
5. The caller may invoke release only when it knows the request was never dispatched.

A reservation left unresolved by a crash remains counted as reserved. This is conservative: it may overstate usage, but it cannot silently free budget that might have been sent to Google.

## Failure behaviour

- Concurrent writers that encounter an existing lock receive LedgerError::Locked; callers should retry with bounded jitter or fail closed.
- A stale lock after an unclean exit is not removed automatically. An operator must inspect the process and ledger before removing it.
- Malformed, unsupported, or inconsistent event history returns a corruption error. Usage totals or projected reservations that overflow `u64` return an explicit overflow error. The ledger never reports corrupt or unrepresentable history as zero usage.
- Every appended event is synchronised before the operation returns.
- This prototype has no compaction, migration, stale-reservation reconciliation, or automatic lock recovery.

## Known limitations and next hardening work

- The create-new lock protocol needs real multi-process tests on Windows, macOS, and Linux.
- A crash during a line append can leave a malformed final record; the ledger then fails closed and needs an explicit recovery/repair workflow.
- The JSONL file grows indefinitely until a reviewed compaction format exists.
- There is no built-in quota-window scheduler. Callers must provide stable bucket keys and exact window boundaries.
- The backend is synchronous and intended for short local file operations; async callers should isolate it from latency-sensitive executor tasks.
- SQLite remains the preferred candidate for a mature backend once transaction, migration, backup, and cross-platform locking tests are in place.

## API

The library exports `QuotaLedger::open`, `reserve`, `commit`, `release`, and `usage` from `google_workspace::quota_ledger`. The explicit `gws quota` CLI commands use this ledger. Ordinary HTTP request execution is not yet wired to quota reservation or enforcement.