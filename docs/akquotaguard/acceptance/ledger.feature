@akquotaguard @ledger
Feature: Durable local quota reservations
  The JSONL ledger accounts only for reservations made through this local ledger.
  It is not an authoritative Google quota meter.

  Scenario: Reserve, commit, and report locally used units
    Given an empty ledger
    When 5 units are reserved for bucket "drive.files.list" in a quota window
    And that reservation is committed
    Then usage reports 5 committed units for that bucket and window

  Scenario: Release a reservation that was never dispatched
    Given an empty ledger
    And a reservation for 5 units exists
    When the reservation is released
    Then those 5 units are no longer counted as committed or reserved

  Scenario: Include outstanding reservations in hard-limit accounting
    Given a hard limit of 10 units for a bucket and window
    And 7 units are already reserved or committed
    When a request attempts to reserve 4 more units
    Then the reservation is rejected
    And the existing usage remains unchanged

  Scenario: Preserve unresolved reservations after restart
    Given a reservation was written to the ledger
    And the process exits before commit or release
    When the ledger is reopened
    Then the reservation remains counted as outstanding
    And the ledger does not silently free its units

  Scenario: Reject a second writer while the ledger lock is held
    Given one process holds the ledger's exclusive lock
    When another writer attempts a ledger mutation
    Then the second writer receives a locked error
    And no overlapping write is performed

  Scenario: Fail closed on malformed ledger history
    Given the ledger contains a malformed or unsupported event
    When a ledger operation replays the history
    Then the operation returns a corruption error
    And usage is not reported as zero

  Scenario: Preserve record boundaries after an interrupted newline
    Given the final ledger event is valid JSON without its trailing newline
    When a writer appends a subsequent event under the ledger lock
    Then the prior event is terminated before the new event is appended
    And reopening the ledger reads both events independently

  Scenario: Reject arithmetic overflow in ledger totals
    Given existing committed and reserved units would overflow an unsigned 64-bit total
    When the ledger calculates usage or a new reservation
    Then the operation returns an overflow error

  Scenario: Do not automatically remove a stale lock
    Given a lock file remains after an unclean process exit
    When a new process opens the ledger
    Then the operation reports the lock as held
    And it does not delete the lock without operator inspection

  @unix
  Scenario: Restrict ledger and lock file permissions on Unix
    Given the ledger is created on a Unix platform
    When the ledger and lock files are created
    Then their permissions are restricted to the owning user
