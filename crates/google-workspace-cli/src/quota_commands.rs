// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Local quota-ledger commands. These commands never contact Google APIs.

use std::collections::HashMap;

use google_workspace::{
    quota_ledger::QuotaLedger,
    quota_policy::{PolicyDecision, PolicyDenial, QuotaPolicy, UsageSnapshot},
};

use crate::{auth_commands, error::GwsError};

pub fn handle_quota_command(args: &[String]) -> Result<(), GwsError> {
    let Some(command) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(());
    };

    if is_help_flag(command) || has_help_flag_in_options(&args[1..]) {
        print_usage();
        return Ok(());
    }
    if matches!(command, "plan" | "roadmap" | "info") {
        print_plan();
        return Ok(());
    }

    let options = parse_options(&args[1..])?;
    let ledger_path = auth_commands::config_dir().join("quota-ledger.jsonl");
    let ledger = QuotaLedger::open(&ledger_path)
        .map_err(|error| GwsError::Other(anyhow::Error::new(error)))?;

    match command {
        "status" => {
            ensure_options(&options, &["bucket", "window-start", "window-end"])?;
            let bucket = required(&options, "bucket")?;
            let start = parse_i64(required(&options, "window-start")?, "window-start")?;
            let end = parse_i64(required(&options, "window-end")?, "window-end")?;
            let usage = ledger
                .usage(bucket, start, end)
                .map_err(|error| GwsError::Other(anyhow::Error::new(error)))?;
            print_json(serde_json::json!({
                "evidence": "locally_observed",
                "bucket_key": bucket,
                "window_start": start,
                "window_end": end,
                "used": usage.used,
                "reserved": usage.reserved,
                "ledger_location": "GOOGLE_WORKSPACE_CLI_CONFIG_DIR override or default user config directory",
                "scope": "this ledger only",
            }))
        }
        "preflight" => {
            ensure_options(
                &options,
                &[
                    "bucket",
                    "window-start",
                    "window-end",
                    "capacity",
                    "cost",
                    "hard-limit",
                ],
            )?;
            let bucket = required(&options, "bucket")?;
            let start = parse_i64(required(&options, "window-start")?, "window-start")?;
            let end = parse_i64(required(&options, "window-end")?, "window-end")?;
            let capacity = parse_u64(required(&options, "capacity")?, "capacity")?;
            let request_cost = options
                .get("cost")
                .map(|value| parse_u64(value, "cost"))
                .transpose()?;
            let hard_limit = options
                .get("hard-limit")
                .map(|value| parse_u64(value, "hard-limit"))
                .transpose()?;
            let usage = ledger
                .usage(bucket, start, end)
                .map_err(|error| GwsError::Other(anyhow::Error::new(error)))?;
            let observed = usage.used.checked_add(usage.reserved).ok_or_else(|| {
                GwsError::Validation(
                    "Local usage total overflowed; refusing to evaluate preflight.".to_string(),
                )
            })?;
            let policy = QuotaPolicy {
                hard_limit,
                ..QuotaPolicy::default()
            };
            let outcome = policy.evaluate(
                Some(UsageSnapshot {
                    used: observed,
                    capacity,
                }),
                request_cost,
            );
            let (decision, reason) = match &outcome.decision {
                PolicyDecision::Allow => ("allow", None),
                PolicyDecision::Warn => ("warn", None),
                PolicyDecision::RequireApproval => ("require_approval", None),
                PolicyDecision::Deny(PolicyDenial::ArithmeticOverflow) => (
                    "deny",
                    Some(serde_json::json!({"type": "arithmetic_overflow"})),
                ),
                PolicyDecision::Deny(PolicyDenial::HardLimitExceeded { limit, projected }) => (
                    "deny",
                    Some(serde_json::json!({
                        "type": "hard_limit_exceeded",
                        "limit": limit,
                        "projected": projected,
                    })),
                ),
                PolicyDecision::Deny(PolicyDenial::UsageUnknownWithHardLimit) => (
                    "deny",
                    Some(serde_json::json!({"type": "usage_unknown_with_hard_limit"})),
                ),
                PolicyDecision::Deny(PolicyDenial::RequestCostUnknownWithHardLimit) => (
                    "deny",
                    Some(serde_json::json!({"type": "request_cost_unknown_with_hard_limit"})),
                ),
                PolicyDecision::Deny(PolicyDenial::InvalidSnapshot) => (
                    "deny",
                    Some(serde_json::json!({"type": "invalid_usage_snapshot"})),
                ),
                PolicyDecision::Deny(PolicyDenial::InvalidPolicy) => (
                    "deny",
                    Some(serde_json::json!({"type": "invalid_policy"})),
                ),
            };
            print_json(serde_json::json!({
                "decision": decision,
                "reason": reason,
                "evidence": "locally_observed",
                "bucket_key": bucket,
                "window_start": start,
                "window_end": end,
                "observed_used": usage.used,
                "outstanding_reserved": usage.reserved,
                "capacity": capacity,
                "request_cost": request_cost,
                "projected_usage": outcome.projected_usage,
                "warning_threshold": outcome.warning_threshold,
                "hard_limit": hard_limit,
                "note": "Preflight is advisory; reserve separately to atomically claim a hard-limit budget.",
            }))
        }
        "reserve" => {
            ensure_options(
                &options,
                &["bucket", "window-start", "window-end", "units", "hard-limit"],
            )?;
            let bucket = required(&options, "bucket")?;
            let start = parse_i64(required(&options, "window-start")?, "window-start")?;
            let end = parse_i64(required(&options, "window-end")?, "window-end")?;
            let units = parse_u64(required(&options, "units")?, "units")?;
            let hard_limit = parse_u64(required(&options, "hard-limit")?, "hard-limit")?;
            let reservation = ledger
                .reserve(bucket, start, end, units, Some(hard_limit))
                .map_err(|error| GwsError::Other(anyhow::Error::new(error)))?;
            print_json(serde_json::json!({
                "state": "reserved",
                "reservation_id": reservation.id,
                "bucket_key": reservation.bucket_key,
                "window_start": reservation.window_start,
                "window_end": reservation.window_end,
                "units": reservation.units,
                "next_step": "Commit immediately before dispatch, or release only if not dispatched.",
            }))
        }
        "commit" | "release" => {
            ensure_options(&options, &["reservation-id"])?;
            let id = required(&options, "reservation-id")?;
            let result = if command == "commit" {
                ledger.commit(id)
            } else {
                ledger.release(id)
            };
            result.map_err(|error| GwsError::Other(anyhow::Error::new(error)))?;
            print_json(serde_json::json!({
                "state": if command == "commit" { "committed" } else { "released" },
                "reservation_id": id,
            }))
        }
        _ => {
            print_usage();
            Err(GwsError::Validation(format!(
                "Unknown quota command '{command}'. Expected status, preflight, reserve, commit, release, or plan."
            )))
        }
    }
}


fn print_plan() {
    println!("AKQuotaGuard — feature guide and implementation roadmap");
    println!();
    println!("PURPOSE");
    println!("    Local governance for Google Workspace API automation: inspect usage recorded");
    println!("    by this CLI, evaluate proposed work, and reserve a local request budget.");
    println!("    This does NOT read or increase Google's authoritative quota.");
    println!();
    println!("AVAILABLE IN THIS BRANCH");
    println!("    [implemented] status       Read used and outstanding reserved units from this ledger.");
    println!("    [implemented] preflight    Evaluate a proposed cost against supplied capacity and policy.");
    println!("    [implemented] reserve      Atomically reserve local units against the supplied hard limit.");
    println!("    [implemented] commit       Convert a reservation into locally committed usage.");
    println!("    [implemented] release      Release a reservation only when dispatch did not occur.");
    println!("    [implemented] plan         Show this guide and distinguish current from planned work.");
    println!();
    println!("QUICK START");
    println!("    1. Choose a stable, non-sensitive bucket key, e.g. drive.files.list.");
    println!("    2. Supply the quota window boundaries as Unix timestamps.");
    println!("    3. Run gws quota status to inspect this local ledger.");
    println!("    4. Run gws quota preflight with a known capacity and estimated request cost.");
    println!("    5. Run gws quota reserve to atomically claim budget before dispatch.");
    println!("    6. Run gws quota commit immediately before sending the request.");
    println!("       Release only if you know the request was never dispatched.");
    println!();
    println!("EXAMPLE");
    println!("    gws quota preflight --bucket drive.files.list --window-start 0 --window-end 3600 --capacity 100 --cost 1 --hard-limit 90");
    println!("    gws quota reserve --bucket drive.files.list --window-start 0 --window-end 3600 --units 1 --hard-limit 90");
    println!("    gws quota commit --reservation-id <ID>");
    println!();
    println!("IMPORTANT LIMITATIONS");
    println!("    - The ledger is local to this machine/configuration directory.");
    println!("    - It cannot see quota use by other apps, users, devices, or API clients.");
    println!("    - Capacity and request cost are caller-supplied; Google quota units vary by API.");
    println!("    - Preflight is advisory. Reserve requires a caller-supplied hard limit on every call.");
    println!("    - The CLI does not yet persist one administrator-controlled limit per bucket; keep limits consistent.");
    println!("    - Ordinary gws API requests are NOT automatically guarded yet.");
    println!("    - Existing HTTP retry behaviour is unchanged.");
    println!("    - A stale lock or corrupt ledger fails closed and needs operator inspection.");
    println!("    - Never use email addresses, OAuth tokens, document names, or content as bucket keys.");
    println!();
    println!("ROADMAP — NOT YET IMPLEMENTED");
    println!("    [planned] Request-path integration in the shared HTTP executor.");
    println!("    [planned] Google quota error/reason classification and Retry-After observations.");
    println!("    [planned] Interactive approval and policy configuration.");
    println!("    [planned] AgentSON audit-event export (without changing AgentSON v1.2).");
    println!("    [planned] Analytics and measured-vs-estimated reporting.");
    println!("    [planned] Cross-platform multi-process tests, recovery, retention, and ledger compaction.");
    println!("    [under evaluation] SQLite backend after transaction and portability tests.");
    println!();
    println!("HELP");
    println!("    gws quota --help       Command syntax");
    println!("    gws quota plan         This overview and roadmap");
    println!("    gws quota /?           Same as --help");
    println!("    Project documentation: docs/akquotaguard/README.md");
}

fn is_help_flag(argument: &str) -> bool {
    matches!(argument, "--help" | "-h" | "help" | "/?")
}

fn has_help_flag_in_options(args: &[String]) -> bool {
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        if matches!(argument, "--help" | "-h") {
            return true;
        }
        if argument.starts_with("--") && !argument.contains('=') {
            // Match parse_options: only consume a following token when it is
            // accepted as a value. A flag-like token remains visible as help.
            if args
                .get(index + 1)
                .is_some_and(|value| !value.starts_with("--"))
            {
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        index += 1;
    }
    false
}

fn parse_options(args: &[String]) -> Result<HashMap<String, String>, GwsError> {
    let mut options = HashMap::new();
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        let Some(name) = argument.strip_prefix("--") else {
            return Err(GwsError::Validation(format!(
                "Unexpected argument '{argument}'. Options must use --name value."
            )));
        };
        if name.is_empty() || index + 1 >= args.len() || args[index + 1].starts_with("--") {
            return Err(GwsError::Validation(format!(
                "Missing value for option '{argument}'."
            )));
        }
        if options.insert(name.to_string(), args[index + 1].clone()).is_some() {
            return Err(GwsError::Validation(format!(
                "Option '{argument}' was supplied more than once."
            )));
        }
        index += 2;
    }
    Ok(options)
}

fn ensure_options(
    options: &HashMap<String, String>,
    allowed: &[&str],
) -> Result<(), GwsError> {
    if let Some(unknown) = options.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(GwsError::Validation(format!(
            "Unknown option '--{unknown}'."
        )));
    }
    Ok(())
}

fn required<'a>(
    options: &'a HashMap<String, String>,
    name: &str,
) -> Result<&'a str, GwsError> {
    options
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| GwsError::Validation(format!("Required option '--{name}' is missing.")))
}

fn parse_i64(value: &str, name: &str) -> Result<i64, GwsError> {
    value.parse().map_err(|_| {
        GwsError::Validation(format!("Option '--{name}' must be a signed integer."))
    })
}

fn parse_u64(value: &str, name: &str) -> Result<u64, GwsError> {
    value.parse().map_err(|_| {
        GwsError::Validation(format!("Option '--{name}' must be a non-negative integer."))
    })
}

fn print_json(value: serde_json::Value) -> Result<(), GwsError> {
    let output = serde_json::to_string_pretty(&value)
        .map_err(|error| GwsError::Other(anyhow::Error::new(error)))?;
    println!("{output}");
    Ok(())
}

fn print_usage() {
    println!("gws quota — inspect and manage the local quota ledger");
    println!();
    println!("USAGE:");
    println!("    gws quota [--help|-h|/?]");
    println!("    gws quota plan");
    println!("    gws quota roadmap");
    println!("    gws quota info");
    println!("    gws quota status --bucket KEY --window-start UNIX --window-end UNIX");
    println!("    gws quota preflight --bucket KEY --window-start UNIX --window-end UNIX --capacity N [--cost N] [--hard-limit N]");
    println!("    gws quota reserve --bucket KEY --window-start UNIX --window-end UNIX --units N --hard-limit N");
    println!("    gws quota commit --reservation-id ID");
    println!("    gws quota release --reservation-id ID");
    println!();
    println!("Run gws quota plan for the feature guide, examples, limitations, and roadmap.");
    println!("The ledger is local-only and does not report Google's authoritative quota.");
    println!("Commit a reservation immediately before dispatch. Release only if not dispatched.");
    println!("A stale lock or corrupt ledger fails closed and requires operator inspection.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_aliases_are_recognised_in_command_position() {
        for alias in ["--help", "-h", "help", "/?"] {
            assert!(is_help_flag(alias));
        }
        assert!(!is_help_flag("--hard-limit"));
    }

    #[test]
    fn help_detection_does_not_consume_option_values() {
        for value in ["help", "-h", "/?"] {
            let args = vec!["--bucket".to_string(), value.to_string()];
            assert!(!has_help_flag_in_options(&args));
            assert!(parse_options(&args).is_ok());
        }
        assert!(has_help_flag_in_options(&[
            "--bucket".to_string(),
            "x".to_string(),
            "--help".to_string(),
        ]));
        assert!(has_help_flag_in_options(&["-h".to_string()]));
    }

    #[test]
    fn help_detection_preserves_flags_rejected_as_option_values() {
        let args = vec!["--bucket".to_string(), "--help".to_string()];
        assert!(has_help_flag_in_options(&args));
        assert!(parse_options(&args).is_err());
    }

    #[test]
    fn options_require_values_and_reject_duplicates() {
        let missing = vec!["--bucket".to_string()];
        assert!(parse_options(&missing).is_err());

        let duplicate = vec![
            "--bucket".to_string(),
            "one".to_string(),
            "--bucket".to_string(),
            "two".to_string(),
        ];
        assert!(parse_options(&duplicate).is_err());
    }

    #[test]
    fn option_parser_accepts_values_and_rejects_positionals() {
        let args = vec![
            "--bucket".to_string(),
            "drive.files.list".to_string(),
            "--units".to_string(),
            "2".to_string(),
        ];
        let parsed = parse_options(&args).unwrap();
        assert_eq!(parsed.get("bucket").map(String::as_str), Some("drive.files.list"));
        assert_eq!(parsed.get("units").map(String::as_str), Some("2"));
        assert!(parse_options(&["status".to_string()]).is_err());
    }
}
