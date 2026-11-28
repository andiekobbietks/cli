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

//! Deterministic local quota policy primitives.
//!
//! These policies govern this process's view of proposed work. They do not
//! query, reserve, or override provider-side quota. Callers must supply usage
//! observations and must label their provenance separately.

/// Local policy for one quota bucket (for example, a project/method/window).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaPolicy {
    /// Warning thresholds as percentages, e.g. [70, 85, 95].
    pub warning_thresholds: Vec<u8>,
    /// Require explicit approval at or above this projected percentage.
    pub approval_threshold: Option<u8>,
    /// Maximum locally permitted usage units in this bucket.
    pub hard_limit: Option<u64>,
}

impl Default for QuotaPolicy {
    fn default() -> Self {
        Self {
            warning_thresholds: vec![70, 85, 95],
            approval_threshold: Some(95),
            hard_limit: None,
        }
    }
}

/// A usage observation supplied by a ledger or caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageSnapshot {
    /// Units already observed in the current quota window.
    pub used: u64,
    /// Configured capacity for percentage-based thresholds.
    pub capacity: u64,
}

/// Result of evaluating a proposed request against local policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyOutcome {
    pub decision: PolicyDecision,
    /// Projected usage, when a usage snapshot was available.
    pub projected_usage: Option<u64>,
    /// Highest warning threshold crossed, if any.
    pub warning_threshold: Option<u8>,
}

/// A policy decision. A caller must not execute a request for Deny or
/// RequireApproval until the relevant condition has been resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyDecision {
    Allow,
    Warn,
    RequireApproval,
    Deny(PolicyDenial),
}

/// Reasons a local policy can deny a proposed request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyDenial {
    HardLimitExceeded { limit: u64, projected: u64 },
    ArithmeticOverflow,
    UsageUnknownWithHardLimit,
    RequestCostUnknownWithHardLimit,
    InvalidSnapshot,
    InvalidPolicy,
}

impl QuotaPolicy {
    /// Evaluate a proposed request cost in quota units.
    ///
    /// Unknown usage is permitted in observe-only mode, but fails closed when
    /// a hard limit is configured because that limit cannot be enforced
    /// without a trustworthy counter. A zero capacity is invalid for
    /// percentage-based policy.
    pub fn evaluate(
        &self,
        usage: Option<UsageSnapshot>,
        request_cost: Option<u64>,
    ) -> PolicyOutcome {
        if self.warning_thresholds.iter().any(|v| *v == 0 || *v > 100)
            || self.approval_threshold.is_some_and(|v| v == 0 || v > 100)
        {
            return denied(PolicyDenial::InvalidPolicy, None);
        }

        let Some(snapshot) = usage else {
            return if self.hard_limit.is_some() {
                denied(PolicyDenial::UsageUnknownWithHardLimit, None)
            } else {
                PolicyOutcome {
                    decision: PolicyDecision::Allow,
                    projected_usage: None,
                    warning_threshold: None,
                }
            };
        };

        if snapshot.capacity == 0 || snapshot.used > snapshot.capacity {
            return denied(PolicyDenial::InvalidSnapshot, None);
        }

        let Some(request_cost) = request_cost else {
            if self.hard_limit.is_some() {
                return denied(PolicyDenial::RequestCostUnknownWithHardLimit, None);
            }
            let numerator = (snapshot.used as u128) * 100;
            let denominator = snapshot.capacity as u128;
            let percent = numerator.div_ceil(denominator).min(100) as u8;
            let warning = self
                .warning_thresholds
                .iter()
                .copied()
                .filter(|threshold| percent >= *threshold)
                .max();
            let decision = if self
                .approval_threshold
                .is_some_and(|threshold| percent >= threshold)
            {
                PolicyDecision::RequireApproval
            } else if warning.is_some() {
                PolicyDecision::Warn
            } else {
                PolicyDecision::Allow
            };
            return PolicyOutcome {
                decision,
                projected_usage: None,
                warning_threshold: warning,
            };
        };

        let Some(projected) = snapshot.used.checked_add(request_cost) else {
            return denied(PolicyDenial::ArithmeticOverflow, None);
        };
        if let Some(limit) = self.hard_limit {
            if projected > limit {
                return denied(
                    PolicyDenial::HardLimitExceeded { limit, projected },
                    Some(projected),
                );
            }
        }

        let numerator = (projected as u128) * 100;
        let denominator = snapshot.capacity as u128;
        let percent = numerator.div_ceil(denominator).min(100) as u8;
        let warning = self
            .warning_thresholds
            .iter()
            .copied()
            .filter(|threshold| percent >= *threshold)
            .max();

        let decision = if self
            .approval_threshold
            .is_some_and(|threshold| percent >= threshold)
        {
            PolicyDecision::RequireApproval
        } else if warning.is_some() {
            PolicyDecision::Warn
        } else {
            PolicyDecision::Allow
        };

        PolicyOutcome {
            decision,
            projected_usage: Some(projected),
            warning_threshold: warning,
        }
    }
}

fn denied(reason: PolicyDenial, projected_usage: Option<u64>) -> PolicyOutcome {
    PolicyOutcome {
        decision: PolicyDecision::Deny(reason),
        projected_usage,
        warning_threshold: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(used: u64, capacity: u64) -> Option<UsageSnapshot> {
        Some(UsageSnapshot { used, capacity })
    }

    #[test]
    fn default_policy_allows_low_usage() {
        let result = QuotaPolicy::default().evaluate(snapshot(10, 100), Some(5));
        assert_eq!(result.decision, PolicyDecision::Allow);
        assert_eq!(result.projected_usage, Some(15));
    }

    #[test]
    fn warning_uses_highest_crossed_threshold() {
        let result = QuotaPolicy::default().evaluate(snapshot(80, 100), Some(6));
        assert_eq!(result.decision, PolicyDecision::Warn);
        assert_eq!(result.warning_threshold, Some(85));
    }

    #[test]
    fn approval_is_required_at_ninety_five_percent() {
        let result = QuotaPolicy::default().evaluate(snapshot(90, 100), Some(5));
        assert_eq!(result.decision, PolicyDecision::RequireApproval);
        assert_eq!(result.warning_threshold, Some(95));
    }

    #[test]
    fn hard_limit_blocks_projected_overrun() {
        let policy = QuotaPolicy {
            hard_limit: Some(100),
            ..QuotaPolicy::default()
        };
        let result = policy.evaluate(snapshot(95, 100), Some(6));
        assert_eq!(
            result.decision,
            PolicyDecision::Deny(PolicyDenial::HardLimitExceeded {
                limit: 100,
                projected: 101,
            })
        );
    }

    #[test]
    fn hard_limit_allows_exact_limit() {
        let policy = QuotaPolicy {
            hard_limit: Some(100),
            ..QuotaPolicy::default()
        };
        let result = policy.evaluate(snapshot(95, 100), Some(5));
        assert_eq!(result.decision, PolicyDecision::RequireApproval);
    }

    #[test]
    fn unknown_usage_is_allowed_without_hard_limit() {
        let result = QuotaPolicy::default().evaluate(None, Some(1));
        assert_eq!(result.decision, PolicyDecision::Allow);
        assert_eq!(result.projected_usage, None);
    }

    #[test]
    fn unknown_usage_fails_closed_with_hard_limit() {
        let policy = QuotaPolicy {
            hard_limit: Some(100),
            ..QuotaPolicy::default()
        };
        let result = policy.evaluate(None, Some(1));
        assert_eq!(
            result.decision,
            PolicyDecision::Deny(PolicyDenial::UsageUnknownWithHardLimit)
        );
    }

    #[test]
    fn invalid_snapshots_and_policies_are_denied() {
        assert_eq!(
            QuotaPolicy::default().evaluate(snapshot(1, 0), Some(1)).decision,
            PolicyDecision::Deny(PolicyDenial::InvalidSnapshot)
        );
        let invalid = QuotaPolicy {
            warning_thresholds: vec![101],
            ..QuotaPolicy::default()
        };
        assert_eq!(
            invalid.evaluate(snapshot(1, 100), Some(1)).decision,
            PolicyDecision::Deny(PolicyDenial::InvalidPolicy)
        );
        let zero_threshold = QuotaPolicy {
            warning_thresholds: vec![0],
            ..QuotaPolicy::default()
        };
        assert_eq!(
            zero_threshold.evaluate(snapshot(1, 100), Some(1)).decision,
            PolicyDecision::Deny(PolicyDenial::InvalidPolicy)
        );
    }

    #[test]
    fn unknown_request_cost_fails_closed_with_hard_limit() {
        let policy = QuotaPolicy {
            hard_limit: Some(100),
            ..QuotaPolicy::default()
        };
        let result = policy.evaluate(snapshot(10, 100), None);
        assert_eq!(
            result.decision,
            PolicyDecision::Deny(PolicyDenial::RequestCostUnknownWithHardLimit)
        );
        assert_eq!(result.projected_usage, None);
    }

    #[test]
    fn unknown_request_cost_still_warns_on_current_observed_usage() {
        let result = QuotaPolicy::default().evaluate(snapshot(85, 100), None);
        assert_eq!(result.decision, PolicyDecision::Warn);
        assert_eq!(result.warning_threshold, Some(85));
        assert_eq!(result.projected_usage, None);
    }

    #[test]
    fn fractional_percentage_rounds_up_at_warning_boundary() {
        let result = QuotaPolicy::default().evaluate(snapshot(690, 1000), Some(9));
        assert_eq!(result.decision, PolicyDecision::Warn);
        assert_eq!(result.warning_threshold, Some(70));
    }

    #[test]
    fn projected_usage_overflow_is_denied_even_at_maximum_hard_limit() {
        let policy = QuotaPolicy {
            hard_limit: Some(u64::MAX),
            ..QuotaPolicy::default()
        };
        let result = policy.evaluate(snapshot(u64::MAX - 2, u64::MAX), Some(10));
        assert_eq!(
            result.decision,
            PolicyDecision::Deny(PolicyDenial::HardLimitExceeded {
                limit: u64::MAX - 1,
                projected: u64::MAX,
            })
        );
    }
}
