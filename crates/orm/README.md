# flanforge-orm

sea-orm entities for the daemon's database, the conversions between rows and
the `flanforge-core` records, and the SQLite stores and services built on them.

- `entities`: allocations, hot guests, warm images, events, users, sessions
  and the meta row. The schema itself belongs to `flanforge-migrations`.
- Stores implement the `flanforge-store` traits: `SqliteAllocationStore`,
  `SqliteHotGuestStore`, `SqliteWarmImageStore` and `SqliteEventSink`.
- Services serve the web UI: `UserService` (accounts and PHC strings only;
  hashing is `flanforge-webui-auth`'s), `SessionService` (sessions stored by
  token hash) and `HistoryService` (cursor-paged allocation history).
- `prune_history` bounds events and terminal allocations by age and row count.
  The caps are constants, and unfinished allocations are never pruned.
- `ensure_state_dir_identity` binds the database to one state directory and
  refuses a mismatch, which catches two daemons sharing one `db_path`.
- `import_json_state` backfills the older per-file JSON state once. It is
  idempotent, archives each file after its table is written and quarantines
  an unreadable record instead of failing. Run it under the state lock, after
  migrations and before recovery.
