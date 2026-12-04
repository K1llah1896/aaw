# Spec Delta

## ADDED Requirements

### Requirement: Stored sessions can be read back without modification

The application SHALL be able to read every stored session back in the order the
sessions were stored, including rows written by an older schema, and reading
SHALL NOT modify the database file or any stored row.

#### Scenario: Rows are read in insertion order
- **WHEN** the stored sessions are read back
- **THEN** they arrive in the order they were recorded, earliest first

#### Scenario: Row from an older schema
- **WHEN** a stored session was written before the training scale or the monitor DPI was recorded
- **THEN** it is read back with those values absent rather than substituted with a default

#### Scenario: Reading leaves the file unchanged
- **WHEN** the stored sessions are read back while the application keeps running
- **THEN** the database file, its schema version and every stored row are unchanged by the read
