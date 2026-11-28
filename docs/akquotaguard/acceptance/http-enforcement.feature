@akquotaguard @http @pending
Feature: Quota enforcement at the Google Workspace HTTP boundary
  These are required acceptance scenarios for a future integration.
  They are specifications only: the current implementation does not intercept
  ordinary Google Workspace HTTP requests, and these scenarios are not passing
  tests or implemented behaviour.

  Scenario: Block before dispatch when a local hard budget would be exceeded
    Given a configured local hard budget
    And locally observed usage is 95 units out of 100
    When a proposed request costs 10 units
    Then the request is denied before any HTTP dispatch
    And the denial is recorded in the local audit trail

  Scenario: Observe a Google quota-exceeded response
    Given an HTTP response is 403 with a structured quotaExceeded reason
    When the response observer processes the response
    Then it classifies the response as quota exhaustion
    And it does not classify unrelated 403 permission errors as quota exhaustion

  Scenario: Honour Retry-After without creating a retry storm
    Given Google responds with HTTP 429 and a valid Retry-After value
    When the retry policy processes the response
    Then the client waits no less than the instructed delay
    And the configured retry cap is respected

  Scenario: Do not replay a non-idempotent write unsafely
    Given a write request is not known to be safely replayable
    And Google returns a transient error
    When retry handling evaluates the request
    Then the write is not automatically replayed

  Scenario: Account for each page and retry attempt
    Given a paginated request requires multiple HTTP calls
    When each page and retry is dispatched
    Then each actual attempt is accounted for using a documented cost rule
