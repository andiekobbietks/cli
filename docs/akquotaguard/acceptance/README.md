# AKQuotaGuard acceptance specifications

These Gherkin files make expected behaviour reviewable and give future tests a
stable acceptance contract.

## Execution status

The `.feature` files are currently **specification documents**, not executable
Cucumber tests. The repository does not currently configure a Gherkin runner or
step definitions. Do not count these scenarios as automated test passes.

| Feature | Scope | Status |
|---|---|---|
| `policy.feature` | Thresholds, approval, hard limits, unknown inputs, invalid inputs, overflow | Implemented policy API; unit tests exist |
| `ledger.feature` | Reservation lifecycle, accounting, crash/reopen, locking, corruption, overflow, permissions | Implemented JSONL prototype; unit tests exist; cross-process and cross-platform validation remains |
| `cli.feature` | Help, roadmap, parsing, required hard limit, invalid arguments | Implemented CLI surface; unit tests exist |
| `http-enforcement.feature` | Pre-dispatch gating, Google error classification, retry safety, page accounting | **Pending**; ordinary HTTP request execution is not integrated |
| `accountability.feature` | Correlation, unknown outcomes, privacy, AgentSON validation, report isolation | **Pending**; event exporter and schema-validation pipeline are not implemented |

## Coverage rules

- A specification is not evidence that a behaviour is implemented.
- Unit tests are not evidence that a test passed until CI or a local run reports success.
- The current policy, ledger, and CLI tests are Rust unit tests. Their count is not a coverage percentage.
- The HTTP and accountability features are tagged `@pending` and must remain out of any claimed passing acceptance suite until request-path enforcement, event export, and schema validation are implemented.
- Keep the ledger's conservative crash semantics: unresolved reservations remain counted; malformed history and stale locks fail closed.
- Add scenarios only for a distinct requirement, defect, boundary, or operational failure mode. Avoid duplicating equivalent examples merely to inflate scenario counts.

## Release gate

Do not mark this feature production-ready until all of the following are evidenced:

1. `cargo fmt --all -- --check` passes.
2. `cargo test --workspace` passes on Linux, macOS, and Windows.
3. `cargo clippy --workspace -- -D warnings` passes.
4. Multi-process reservation contention and interrupted-write recovery are tested on supported platforms.
5. Disk-full and permission-denied behaviour is tested or explicitly bounded and documented.
6. Code review has no unresolved actionable findings.
7. HTTP enforcement remains explicitly out of scope until its pending scenarios are implemented and tested.
