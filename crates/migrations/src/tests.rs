use sea_orm::{ConnectionTrait, Statement};

use super::*;

async fn table_names(connection: &sea_orm::DatabaseConnection) -> Vec<String> {
    let rows = connection
        .query_all_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
        ))
        .await
        .unwrap_or_else(|error| unreachable!("query sqlite_master: {error}"));
    rows.iter()
        .filter_map(|row| row.try_get::<String>("", "name").ok())
        .collect()
}

#[tokio::test]
async fn connect_creates_the_file_and_applies_every_migration() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("tempdir: {error}"));
    let db_path = directory.path().join("flanforge.db");
    let connection = connect_and_migrate(&db_path)
        .await
        .unwrap_or_else(|error| unreachable!("connect: {error}"));

    assert!(db_path.is_file());
    let tables = table_names(&connection).await;
    for table in [
        "meta",
        "allocations",
        "hot_guests",
        "warm_images",
        "events",
        "users",
        "sessions",
    ] {
        assert!(tables.iter().any(|name| name == table), "missing {table}");
    }
    let recorded = connection
        .query_all_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT version FROM seaql_migrations ORDER BY version",
        ))
        .await
        .unwrap_or_else(|error| unreachable!("query seaql_migrations: {error}"));
    assert_eq!(recorded.len(), crate::migrator::MIGRATIONS.len());
}

#[tokio::test]
async fn a_second_connect_is_idempotent() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("tempdir: {error}"));
    let db_path = directory.path().join("flanforge.db");
    drop(
        connect_and_migrate(&db_path)
            .await
            .unwrap_or_else(|error| unreachable!("first connect: {error}")),
    );
    drop(
        connect_and_migrate(&db_path)
            .await
            .unwrap_or_else(|error| unreachable!("second connect: {error}")),
    );
}

async fn installed_database(path: &std::path::Path) -> sea_orm::DatabaseConnection {
    use sea_orm::sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

    let pool = SqlitePoolOptions::new()
        .max_connections(2)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Wal)
                .foreign_keys(true),
        )
        .await
        .unwrap_or_else(|error| unreachable!("open installed database: {error}"));
    let connection = sea_orm::SqlxSqliteConnector::from_sqlx_sqlite_pool(pool);
    crate::runner::apply_pending(&connection, &crate::migrator::MIGRATIONS[..7])
        .await
        .unwrap_or_else(|error| unreachable!("installed schema: {error}"));
    connection
}

const ALLOCATION_ID: &str = "00000000-0000-4000-8000-000000000001";

async fn seed_allocation(connection: &sea_orm::DatabaseConnection) {
    use crate::m0002_create_allocations::Allocations;
    use sea_orm::sea_query::Query;

    let insert = Query::insert()
        .into_table(Allocations::Table)
        .columns([
            Allocations::Id,
            Allocations::Profile,
            Allocations::Repository,
            Allocations::RunId,
            Allocations::RunAttempt,
            Allocations::State,
            Allocations::Mode,
            Allocations::Origin,
            Allocations::VmName,
            Allocations::RunnerLabel,
            Allocations::CreatedAtUnix,
            Allocations::UpdatedAtUnix,
        ])
        .values([
            ALLOCATION_ID.into(),
            "project".into(),
            "owner/project".into(),
            42.into(),
            1.into(),
            "completed".into(),
            "cold".into(),
            "\"cloned\"".into(),
            "ci-old-job".into(),
            "linux-project".into(),
            1.into(),
            2.into(),
        ])
        .unwrap_or_else(|error| unreachable!("insert: {error}"))
        .to_owned();
    connection
        .execute(&insert)
        .await
        .unwrap_or_else(|error| unreachable!("seed allocation: {error}"));
}

async fn allocation_columns(connection: &sea_orm::DatabaseConnection) -> Vec<String> {
    let rows = connection
        .query_all_raw(Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Sqlite,
            "SELECT name FROM pragma_table_info(?)",
            ["allocations".into()],
        ))
        .await
        .unwrap_or_else(|error| unreachable!("allocation columns: {error}"));
    rows.iter()
        .map(|row| {
            row.try_get("", "name")
                .unwrap_or_else(|error| unreachable!("column name: {error}"))
        })
        .collect()
}

async fn recorded_versions(connection: &sea_orm::DatabaseConnection) -> Vec<String> {
    use sea_orm::sea_query::{Alias, Query};

    let rows = connection
        .query_all(
            &Query::select()
                .column(Alias::new("version"))
                .from(Alias::new("seaql_migrations"))
                .to_owned(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("migration receipts: {error}"));
    rows.iter()
        .map(|row| {
            row.try_get("", "version")
                .unwrap_or_else(|error| unreachable!("migration version: {error}"))
        })
        .collect()
}

async fn ensure_allocation_survives(connection: &sea_orm::DatabaseConnection) {
    use crate::m0002_create_allocations::Allocations;
    use sea_orm::sea_query::{Alias, Query};

    let row = connection
        .query_one(
            &Query::select()
                .column(Allocations::Id)
                .column(Alias::new("job_name"))
                .column(Alias::new("hot_release"))
                .from(Allocations::Table)
                .to_owned(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("read allocation: {error}"))
        .unwrap_or_else(|| unreachable!("existing allocation"));
    assert_eq!(
        row.try_get::<String>("", "id").ok().as_deref(),
        Some(ALLOCATION_ID)
    );
    assert_eq!(
        row.try_get::<Option<String>>("", "job_name").ok(),
        Some(None)
    );
    assert_eq!(
        row.try_get::<Option<String>>("", "hot_release").ok(),
        Some(None)
    );
    assert_eq!(
        recorded_versions(connection).await.len(),
        crate::migrator::MIGRATIONS.len()
    );
}

#[tokio::test]
async fn selected_job_migration_preserves_an_existing_allocation_after_reopen() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("tempdir: {error}"));
    let path = directory.path().join("installed.db");
    let connection = installed_database(&path).await;
    seed_allocation(&connection).await;
    crate::runner::apply_pending(&connection, crate::migrator::MIGRATIONS)
        .await
        .unwrap_or_else(|error| unreachable!("upgrade: {error}"));
    connection
        .close()
        .await
        .unwrap_or_else(|error| unreachable!("close: {error}"));
    let reopened = connect_and_migrate(&path)
        .await
        .unwrap_or_else(|error| unreachable!("reopen upgraded database: {error}"));
    ensure_allocation_survives(&reopened).await;
}

#[tokio::test]
async fn an_interrupted_receipt_rolls_back_the_column_and_retries_after_reopen() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("tempdir: {error}"));
    let path = directory.path().join("installed.db");
    let connection = installed_database(&path).await;
    seed_allocation(&connection).await;
    connection
        .execute_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "CREATE TRIGGER block_receipt BEFORE INSERT ON seaql_migrations \
         WHEN NEW.version = 'm0008_allocation_job_name' \
         BEGIN SELECT RAISE(ABORT, 'receipt blocked'); END",
        ))
        .await
        .unwrap_or_else(|error| unreachable!("install interruption: {error}"));
    let error = crate::runner::apply_pending(&connection, crate::migrator::MIGRATIONS)
        .await
        .err()
        .unwrap_or_else(|| unreachable!("receipt insertion must fail"));
    assert!(error.to_string().contains("receipt blocked"));
    connection
        .close()
        .await
        .unwrap_or_else(|error| unreachable!("close failed upgrade: {error}"));

    let reopened = installed_database(&path).await;
    assert!(
        !allocation_columns(&reopened)
            .await
            .iter()
            .any(|name| name == "job_name")
    );
    assert_eq!(recorded_versions(&reopened).await.len(), 7);
    reopened
        .execute_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Sqlite,
            "DROP TRIGGER block_receipt",
        ))
        .await
        .unwrap_or_else(|error| unreachable!("remove interruption: {error}"));
    reopened
        .close()
        .await
        .unwrap_or_else(|error| unreachable!("close old database: {error}"));
    let upgraded = connect_and_migrate(&path)
        .await
        .unwrap_or_else(|error| unreachable!("retry upgrade: {error}"));
    ensure_allocation_survives(&upgraded).await;
}

#[tokio::test]
async fn an_incompatible_existing_column_is_not_marked_applied() {
    use crate::m0002_create_allocations::Allocations;
    use sea_orm::sea_query::{Alias, ColumnDef, Table};

    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("tempdir: {error}"));
    let path = directory.path().join("installed.db");
    let connection = installed_database(&path).await;
    connection
        .execute(
            &Table::alter()
                .table(Allocations::Table)
                .add_column(
                    ColumnDef::new(Alias::new("job_name"))
                        .integer()
                        .not_null()
                        .default(0),
                )
                .to_owned(),
        )
        .await
        .unwrap_or_else(|error| unreachable!("conflicting column: {error}"));
    assert!(
        crate::runner::apply_pending(&connection, crate::migrator::MIGRATIONS)
            .await
            .is_err()
    );
    assert_eq!(recorded_versions(&connection).await.len(), 7);
    connection
        .close()
        .await
        .unwrap_or_else(|error| unreachable!("close conflicting database: {error}"));
    assert!(connect_and_migrate(&path).await.is_err());
}
