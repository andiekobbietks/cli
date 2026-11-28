@akquotaguard @cli
Feature: Quota command-line interface

  Scenario: Show quota command help
    When the user runs "gws quota --help"
    Then quota command syntax and supported subcommands are displayed

  Scenario: Show the quota implementation roadmap
    When the user runs "gws quota plan"
    Then implemented capabilities and limitations are displayed
    And planned request-path integration is not described as implemented

  Scenario: Accept help aliases in command position
    When the user runs "gws quota help"
    Then quota command help is displayed

  Scenario: Treat help-like strings as ordinary option values
    Given the user supplies "help", "-h", or "/?" as a bucket value
    When the user runs a valid quota reservation command
    Then the value is parsed as the bucket value
    And help is not displayed in place of the reservation

  Scenario: Require a caller-supplied hard limit for CLI reservations
    Given the user omits the hard-limit option
    When the user runs "gws quota reserve"
    Then the command rejects the invocation
    And no unbounded reservation is created

  Scenario: Report invalid or incomplete arguments
    Given a required option is missing or an option value is malformed
    When the user runs a quota command
    Then the command returns an actionable argument error
    And it does not mutate the ledger
