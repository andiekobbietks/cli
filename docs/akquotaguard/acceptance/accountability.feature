@akquotaguard @accountability @pending
Feature: Evidence-linked quota accountability
  Observable request activity is recorded without secrets or private reasoning.
  These are acceptance specifications until the event exporter and validators exist.

  Scenario: Correlate a complete request lifecycle
    Given a request has a stable correlation ID
    When policy decision, reservation, dispatch, response, and resolution occur
    Then each event carries the same correlation ID
    And the reservation ID links reservation and resolution

  Scenario: Record a denial without dispatch
    Given local policy denies a proposed request
    When the denial is recorded
    Then a quota decision event exists
    And no HTTP dispatch event exists

  Scenario: Preserve unknown outcome after a dispatch timeout
    Given a request may have been sent
    And the client times out before receiving a response
    When the request lifecycle is reconciled
    Then the outcome is marked unknown
    And the reservation is not automatically released

  Scenario: Release only a definitely undispatched request
    Given a request is denied before transport dispatch
    When its reservation is released
    Then the release includes an explicit reason
    And the audit trail links it to the original reservation

  Scenario: Distinguish server evidence from local estimates
    Given Google returns HTTP 429 with Retry-After
    When the response is recorded
    Then the response status and retry guidance are marked server-reported
    And remaining quota is not inferred from that response

  Scenario: Preserve missing telemetry as unknown
    Given a response or usage counter is unavailable
    When the report is generated
    Then the value remains unknown
    And it is not converted to zero

  Scenario: Exclude secrets and sensitive content
    Given a request contains OAuth credentials and private Workspace content
    When the audit event is exported
    Then credentials and private content are absent
    And observable method identity and decision evidence remain

  Scenario: Validate the portable trace against AgentSON v1.2
    Given a quota lifecycle trace is exported
    When the AgentSON v1.2 validator checks it
    Then the trace passes the canonical schema
    And no unsupported primitive or arbitrary top-level field is present

  Scenario: Preserve enforcement when report generation fails
    Given quota enforcement has completed and its events are frozen
    When optional report generation fails
    Then the enforcement result remains unchanged
    And the original trace and digest remain available
