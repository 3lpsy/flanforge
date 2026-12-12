# flanforge-migrations

The daemon's SQLite schema: how the database is opened and the ordered
migration set. Entities and stores live in `flanforge-orm`.

- `connect_and_migrate` opens or creates the file in WAL mode with a busy
  timeout and applies every pending migration before returning. A failure
  must abort startup before any listener binds.
- Migrations are `m<NNNN>_<change>.rs`, applied in order by a small runner.
  Each step's schema change and its bookkeeping row commit together, so an
  interrupted start retries safely.
- The bookkeeping table keeps sea-orm-migration's shape, so a database that
  framework created keeps its history.
- A shipped migration is never edited. A schema change is a new file that
  accounts for existing data.
