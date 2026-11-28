@akquotaguard @policy
Feature: Local quota policy decisions
  The policy evaluator makes deterministic decisions from configured local limits.
  It does not claim to know Google's authoritative remaining quota.

  Scenario: Allow a request below all warning thresholds
    Given a valid policy with a hard limit of 100 units
    And locally observed usage is 20 units
    And the proposed request costs 1 unit
    When the policy evaluates the request
    Then the decision is allow
    And projected usage is 21 units

  Scenario: Warn when projected usage reaches the first threshold
    Given warning thresholds of 70, 85, and 95 percent
    And a hard limit of 100 units
    And locally observed usage is 69 units
    When a request costing 1 unit is evaluated
    Then the decision includes the 70 percent warning

  Scenario: Require approval at the configured approval threshold
    Given a hard limit of 100 units
    And an approval threshold of 95 percent
    And locally observed usage is 94 units
    When a request costing 1 unit is evaluated
    Then the decision is require approval

  Scenario: Deny a request that would exceed the hard limit
    Given a hard limit of 100 units
    And locally observed usage is 95 units
    When a request costing 6 units is evaluated
    Then the decision is deny
    And the reason identifies the hard limit

  Scenario: Fail closed when request cost is unknown under a hard limit
    Given a hard limit is configured
    And the proposed request cost is unknown
    When the policy evaluates the request
    Then the decision is deny
    And the reason identifies unknown cost

  Scenario: Fail closed when usage is unknown under a hard limit
    Given a hard limit is configured
    And the usage snapshot is unknown
    When the policy evaluates a proposed request
    Then the decision is deny
    And the reason identifies unknown usage

  Scenario: Deny arithmetic overflow
    Given a valid policy
    And projected usage cannot be represented as an unsigned 64-bit integer
    When the policy evaluates the request
    Then the decision is deny
    And the reason identifies arithmetic overflow

  Scenario: Reject an invalid policy or snapshot
    Given a policy or usage snapshot violates its invariants
    When the policy evaluates the request
    Then the decision is deny
    And the result identifies the invalid input
