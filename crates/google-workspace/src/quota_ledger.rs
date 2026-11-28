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

//! Durable, append-only local quota ledger.
//!
//! This first backend uses JSON Lines and an atomic create-new lock file so it
//! adds no native dependency to the CLI's cross-platform build. A stale lock
//! after an unclean process exit is deliberately fail-closed and requires
//! operator inspection. SQLite remains a candidate backend after equivalent
//! cross-platform locking and migration tests exist.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

static NEXT_RESERVATION_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum LedgerError {
    #[error("ledger I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("ledger serialisation failed: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("ledger is locked by another process: {0}")]
    Locked(PathBuf),
    #[error("ledger is corrupt at line {line}: {message}")]
    Corrupt { line: usize, message: String },
    #[error("invalid quota bucket or time window")]
    InvalidBucket,
    #[error("reservation was not found: {0}")]
    UnknownReservation(String),
    #[error("reservation has already been resolved: {0}")]
    ReservationResolved(String),
    #[error("quota usage arithmetic overflow; refusing to calculate or reserve against an incomplete total")]
    UsageOverflow,
    #[error("local hard limit exceeded: limit {limit}, projected {projected}")]
    HardLimitExceeded { limit: u64, projected: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageSummary {
    pub used: u64,
    pub reserved: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    pub bucket_key: String,
    pub window_start: i64,
    pub window_end: i64,
    pub units: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum EventKind {
    Reserved,
    Committed,
    Released,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct LedgerEvent {
    schema_version: u8,
    kind: EventKind,
    reservation_id: String,
    bucket_key: String,
    window_start: i64,
    window_end: i64,
    units: u64,
    recorded_at_unix_ms: u128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReservationState {
    Reserved,
    Committed,
    Released,
}

#[derive(Clone, Debug)]
struct ReservationRecord {
    event: LedgerEvent,
    state: ReservationState,
}

/// Append-only ledger. Clones and separately opened instances coordinate
/// through the same lock file when they point to the same ledger path.
#[derive(Clone, Debug)]
pub struct QuotaLedger {
    path: PathBuf,
    lock_path: PathBuf,
}

impl QuotaLedger {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, LedgerError> {
        let path = path.into();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let mut ledger_options = OpenOptions::new();
        ledger_options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            ledger_options.mode(0o600);
        }
        ledger_options.open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        let mut lock_path = path.clone();
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| format!("{value}.lock"))
            .unwrap_or_else(|| "lock".to_string());
        lock_path.set_extension(extension);
        Ok(Self { path, lock_path })
    }

    /// Atomically reserve local units before dispatch. The hard limit includes
    /// both committed usage and all outstanding reservations in this window.
    pub fn reserve(
        &self,
        bucket_key: &str,
        window_start: i64,
        window_end: i64,
        units: u64,
        hard_limit: Option<u64>,
    ) -> Result<Reservation, LedgerError> {
        validate_bucket(bucket_key, window_start, window_end)?;
        let _lock = self.acquire_lock()?;
        let records = self.read_records()?;
        let summary = summarise(&records, bucket_key, window_start, window_end)?;
        let projected = summary
            .used
            .checked_add(summary.reserved)
            .and_then(|total| total.checked_add(units))
            .ok_or(LedgerError::UsageOverflow)?;
        if let Some(limit) = hard_limit {
            if projected > limit {
                return Err(LedgerError::HardLimitExceeded { limit, projected });
            }
        }

        let id = new_reservation_id();
        let event = LedgerEvent {
            schema_version: 1,
            kind: EventKind::Reserved,
            reservation_id: id.clone(),
            bucket_key: bucket_key.to_string(),
            window_start,
            window_end,
            units,
            recorded_at_unix_ms: now_unix_ms()?,
        };
        self.append_event(&event)?;
        Ok(Reservation {
            id,
            bucket_key: bucket_key.to_string(),
            window_start,
            window_end,
            units,
        })
    }

    /// Mark a reservation as consumed. Call immediately before dispatching the
    /// API request so a process crash cannot make dispatched work disappear
    /// from the local usage count.
    pub fn commit(&self, reservation_id: &str) -> Result<(), LedgerError> {
        self.resolve(reservation_id, EventKind::Committed)
    }

    /// Release only when the request is known not to have been dispatched.
    pub fn release(&self, reservation_id: &str) -> Result<(), LedgerError> {
        self.resolve(reservation_id, EventKind::Released)
    }

    pub fn usage(
        &self,
        bucket_key: &str,
        window_start: i64,
        window_end: i64,
    ) -> Result<UsageSummary, LedgerError> {
        validate_bucket(bucket_key, window_start, window_end)?;
        let _lock = self.acquire_lock()?;
        let records = self.read_records()?;
        summarise(&records, bucket_key, window_start, window_end)
    }

    fn resolve(&self, reservation_id: &str, kind: EventKind) -> Result<(), LedgerError> {
        let _lock = self.acquire_lock()?;
        let records = self.read_records()?;
        let record = records
            .get(reservation_id)
            .ok_or_else(|| LedgerError::UnknownReservation(reservation_id.to_string()))?;
        if record.state != ReservationState::Reserved {
            return Err(LedgerError::ReservationResolved(reservation_id.to_string()));
        }
        let mut event = record.event.clone();
        event.kind = kind;
        event.recorded_at_unix_ms = now_unix_ms()?;
        self.append_event(&event)
    }

    fn acquire_lock(&self) -> Result<LedgerLock, LedgerError> {
        let mut lock_options = OpenOptions::new();
        lock_options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            lock_options.mode(0o600);
        }
        match lock_options.open(&self.lock_path) {
            Ok(mut file) => {
                let token = new_reservation_id();
                if let Err(error) = writeln!(file, "pid={}\ntoken={token}", std::process::id()) {
                    let _ = fs::remove_file(&self.lock_path);
                    return Err(LedgerError::Io(error));
                }
                if let Err(error) = file.sync_all() {
                    let _ = fs::remove_file(&self.lock_path);
                    return Err(LedgerError::Io(error));
                }
                Ok(LedgerLock {
                    path: self.lock_path.clone(),
                    token,
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(LedgerError::Locked(self.lock_path.clone()))
            }
            Err(error) => Err(LedgerError::Io(error)),
        }
    }

    fn read_records(&self) -> Result<HashMap<String, ReservationRecord>, LedgerError> {
        let file = File::open(&self.path)?;
        let reader = BufReader::new(file);
        let mut records: HashMap<String, ReservationRecord> = HashMap::new();

        for (index, line) in reader.lines().enumerate() {
            let line_number = index + 1;
            let line = line?;
            if line.trim().is_empty() {
                return Err(LedgerError::Corrupt {
                    line: line_number,
                    message: "blank lines are not valid ledger events".to_string(),
                });
            }
            let event: LedgerEvent = serde_json::from_str(&line).map_err(|error| {
                LedgerError::Corrupt {
                    line: line_number,
                    message: error.to_string(),
                }
            })?;
            if event.schema_version != 1
                || event.reservation_id.is_empty()
                || event.bucket_key.is_empty()
                || event.window_start >= event.window_end
            {
                return Err(LedgerError::Corrupt {
                    line: line_number,
                    message: "invalid event metadata or unsupported schema version".to_string(),
                });
            }

            match event.kind {
                EventKind::Reserved => {
                    if records.contains_key(&event.reservation_id) {
                        return Err(LedgerError::Corrupt {
                            line: line_number,
                            message: "duplicate reservation identifier".to_string(),
                        });
                    }
                    records.insert(
                        event.reservation_id.clone(),
                        ReservationRecord {
                            event,
                            state: ReservationState::Reserved,
                        },
                    );
                }
                EventKind::Committed | EventKind::Released => {
                    let Some(record) = records.get_mut(&event.reservation_id) else {
                        return Err(LedgerError::Corrupt {
                            line: line_number,
                            message: "resolution event has no preceding reservation".to_string(),
                        });
                    };
                    if record.state != ReservationState::Reserved
                        || record.event.bucket_key != event.bucket_key
                        || record.event.window_start != event.window_start
                        || record.event.window_end != event.window_end
                        || record.event.units != event.units
                    {
                        return Err(LedgerError::Corrupt {
                            line: line_number,
                            message: "reservation resolution does not match its original event"
                                .to_string(),
                        });
                    }
                    record.state = if event.kind == EventKind::Committed {
                        ReservationState::Committed
                    } else {
                        ReservationState::Released
                    };
                }
            }
        }
        Ok(records)
    }

    fn append_event(&self, event: &LedgerEvent) -> Result<(), LedgerError> {
        let mut file = OpenOptions::new().read(true).append(true).open(&self.path)?;
        let length = file.metadata()?.len();
        if length > 0 {
            file.seek(SeekFrom::End(-1))?;
            let mut last_byte = [0_u8; 1];
            file.read_exact(&mut last_byte)?;
            if last_byte[0] != b'\n' {
                // A previous process may have completed a JSON event but
                // crashed before writing its record delimiter.
                file.write_all(b"\n")?;
            }
        }
        serde_json::to_writer(&mut file, event)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    }
}

struct LedgerLock {
    path: PathBuf,
    token: String,
}

impl Drop for LedgerLock {
    fn drop(&mut self) {
        let owns_lock = fs::read_to_string(&self.path)
            .map(|contents| contents.lines().any(|line| line.strip_prefix("token=") == Some(self.token.as_str())))
            .unwrap_or(false);
        if owns_lock {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn validate_bucket(
    bucket_key: &str,
    window_start: i64,
    window_end: i64,
) -> Result<(), LedgerError> {
    if bucket_key.trim().is_empty() || window_start >= window_end {
        return Err(LedgerError::InvalidBucket);
    }
    Ok(())
}

fn summarise(
    records: &HashMap<String, ReservationRecord>,
    bucket_key: &str,
    window_start: i64,
    window_end: i64,
) -> Result<UsageSummary, LedgerError> {
    let mut summary = UsageSummary { used: 0, reserved: 0 };
    for record in records.values() {
        let event = &record.event;
        if event.bucket_key != bucket_key
            || event.window_start != window_start
            || event.window_end != window_end
        {
            continue;
        }
        match record.state {
            ReservationState::Committed => {
                summary.used = summary
                    .used
                    .checked_add(event.units)
                    .ok_or(LedgerError::UsageOverflow)?;
            }
            ReservationState::Reserved => {
                summary.reserved = summary
                    .reserved
                    .checked_add(event.units)
                    .ok_or(LedgerError::UsageOverflow)?;
            }
            ReservationState::Released => {}
        }
    }
    Ok(summary)
}

fn new_reservation_id() -> String {
    let sequence = NEXT_RESERVATION_ID.fetch_add(1, Ordering::Relaxed);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{timestamp}-{sequence}", std::process::id())
}

fn now_unix_ms() -> Result<u128, LedgerError> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| {
            LedgerError::Io(std::io::Error::other(error))
        })?
        .as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn ledger() -> (tempfile::TempDir, QuotaLedger) {
        let directory = tempdir().unwrap();
        let path = directory.path().join("quota.jsonl");
        let ledger = QuotaLedger::open(path).unwrap();
        (directory, ledger)
    }

    #[test]
    fn reservation_moves_to_used_when_committed() {
        let (_directory, ledger) = ledger();
        let reservation = ledger.reserve("drive.files.list", 100, 200, 3, Some(10)).unwrap();
        assert_eq!(
            ledger.usage("drive.files.list", 100, 200).unwrap(),
            UsageSummary { used: 0, reserved: 3 }
        );
        ledger.commit(&reservation.id).unwrap();
        assert_eq!(
            ledger.usage("drive.files.list", 100, 200).unwrap(),
            UsageSummary { used: 3, reserved: 0 }
        );
    }

    #[test]
    fn release_removes_outstanding_reservation() {
        let (_directory, ledger) = ledger();
        let reservation = ledger.reserve("gmail.messages.list", 10, 20, 2, Some(5)).unwrap();
        ledger.release(&reservation.id).unwrap();
        assert_eq!(
            ledger.usage("gmail.messages.list", 10, 20).unwrap(),
            UsageSummary { used: 0, reserved: 0 }
        );
    }

    #[test]
    fn hard_limit_counts_committed_and_outstanding_units() {
        let (_directory, ledger) = ledger();
        let reservation = ledger.reserve("drive.files.list", 1, 2, 4, Some(5)).unwrap();
        ledger.commit(&reservation.id).unwrap();
        let _pending = ledger.reserve("drive.files.list", 1, 2, 1, Some(5)).unwrap();
        let error = ledger.reserve("drive.files.list", 1, 2, 1, Some(5)).unwrap_err();
        assert!(matches!(
            error,
            LedgerError::HardLimitExceeded { limit: 5, projected: 6 }
        ));
    }

    #[test]
    fn reservation_arithmetic_overflow_fails_closed_at_maximum_limit() {
        let (_directory, ledger) = ledger();
        ledger
            .reserve("drive.files.list", 1, 2, u64::MAX, Some(u64::MAX))
            .unwrap();
        assert!(matches!(
            ledger.reserve("drive.files.list", 1, 2, 1, Some(u64::MAX)),
            Err(LedgerError::UsageOverflow)
        ));
        assert_eq!(
            ledger.usage("drive.files.list", 1, 2).unwrap(),
            UsageSummary {
                used: 0,
                reserved: u64::MAX,
            }
        );
    }

    #[test]
    fn append_restores_missing_final_jsonl_delimiter() {
        let (directory, ledger) = ledger();
        let first = LedgerEvent {
            schema_version: 1,
            kind: EventKind::Reserved,
            reservation_id: "recovered-delimiter".to_string(),
            bucket_key: "drive.files.list".to_string(),
            window_start: 1,
            window_end: 2,
            units: 2,
            recorded_at_unix_ms: 1,
        };
        fs::write(&ledger.path, serde_json::to_vec(&first).unwrap()).unwrap();

        let _second = ledger
            .reserve("drive.files.list", 1, 2, 1, Some(5))
            .unwrap();
        let reopened = QuotaLedger::open(directory.path().join("quota.jsonl")).unwrap();
        assert_eq!(
            reopened.usage("drive.files.list", 1, 2).unwrap(),
            UsageSummary { used: 0, reserved: 3 }
        );
    }

    #[test]
    fn concurrent_reservations_never_exceed_hard_limit() {
        let (_directory, ledger) = ledger();
        let ledger = std::sync::Arc::new(ledger);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(12));
        let workers: Vec<_> = (0..12)
            .map(|_| {
                let ledger = std::sync::Arc::clone(&ledger);
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    let started = std::time::Instant::now();
                    loop {
                        match ledger.reserve("drive.files.list", 1, 2, 1, Some(5)) {
                            Ok(_reservation) => return true,
                            Err(LedgerError::Locked(_))
                                if started.elapsed() < std::time::Duration::from_secs(5) =>
                            {
                                std::thread::sleep(std::time::Duration::from_millis(1));
                            }
                            Err(LedgerError::HardLimitExceeded { .. }) => return false,
                            Err(error) => panic!("unexpected ledger error: {error}"),
                        }
                    }
                })
            })
            .collect();

        let accepted = workers
            .into_iter()
            .map(|worker| worker.join().expect("worker thread panicked"))
            .filter(|accepted| *accepted)
            .count();
        assert_eq!(accepted, 5);
        assert_eq!(
            ledger.usage("drive.files.list", 1, 2).unwrap(),
            UsageSummary { used: 0, reserved: 5 }
        );
    }

    #[test]
    fn unresolved_reservations_remain_counted_after_reopen() {
        let (directory, ledger) = ledger();
        let reservation = ledger.reserve("calendar.events.list", 1, 2, 2, Some(3)).unwrap();
        let reopened = QuotaLedger::open(directory.path().join("quota.jsonl")).unwrap();
        assert_eq!(
            reopened.usage("calendar.events.list", 1, 2).unwrap(),
            UsageSummary { used: 0, reserved: 2 }
        );
        assert!(!reservation.id.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn ledger_and_lock_files_are_private() {
        use std::os::unix::fs::PermissionsExt;

        let (_directory, ledger) = ledger();
        fs::set_permissions(&ledger.path, fs::Permissions::from_mode(0o644)).unwrap();
        let ledger = QuotaLedger::open(&ledger.path).unwrap();
        assert_eq!(
            fs::metadata(&ledger.path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let lock = ledger.acquire_lock().unwrap();
        assert_eq!(
            fs::metadata(&lock.path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(lock);
    }

    #[test]
    fn stale_lock_fails_closed() {
        let (directory, ledger) = ledger();
        let lock_path = directory.path().join("quota.jsonl.lock");
        File::create(lock_path).unwrap();
        assert!(matches!(
            ledger.reserve("drive.files.list", 1, 2, 1, Some(5)),
            Err(LedgerError::Locked(_))
        ));
    }

    #[test]
    fn malformed_ledger_fails_closed() {
        let (directory, ledger) = ledger();
        fs::write(directory.path().join("quota.jsonl"), b"{not-json}\n").unwrap();
        assert!(matches!(
            ledger.usage("drive.files.list", 1, 2),
            Err(LedgerError::Corrupt { line: 1, .. })
        ));
    }

    #[test]
    fn duplicate_resolution_is_rejected() {
        let (_directory, ledger) = ledger();
        let reservation = ledger.reserve("drive.files.list", 1, 2, 1, Some(5)).unwrap();
        ledger.commit(&reservation.id).unwrap();
        assert!(matches!(
            ledger.commit(&reservation.id),
            Err(LedgerError::ReservationResolved(_))
        ));
    }
}
