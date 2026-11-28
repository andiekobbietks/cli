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

use google_workspace::quota_ledger::QuotaLedger;

use crate::{auth_commands, error::GwsError};

pub fn handle_quota_command(args: &[String]) -> Result<(), GwsError> {
    let Some(command) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(());
    };

    if matches!(command, "--help" | "-h" | "help") {
        print_usage();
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
                "ledger_location": "default user config directory",\n                "scope": "this ledger only",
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
            let hard_limit = options
                .get("hard-limit")
                .map(|value| parse_u64(value, "hard-limit"))
                .transpose()?;
            let reservation = ledger
                .reserve(bucket, start, end, units, hard_limit)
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
                "Unknown quota command '{command}'. Expected status, reserve, commit, or release."
            )))
        }
    }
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
    println!("    gws quota status --bucket KEY --window-start UNIX --window-end UNIX");
    println!("    gws quota reserve --bucket KEY --window-start UNIX --window-end UNIX --units N [--hard-limit N]");
    println!("    gws quota commit --reservation-id ID");
    println!("    gws quota release --reservation-id ID");
    println!();
    println!("The ledger is local-only and does not report Google's authoritative quota.");
    println!("Commit a reservation immediately before dispatch. Release only if not dispatched.");
    println!("A stale lock or corrupt ledger fails closed and requires operator inspection.");
}

#[cfg(test)]
mod tests {
    use super::*;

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
