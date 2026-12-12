use async_trait::async_trait;
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, DbErr, DeriveIden,
    sea_query::{ColumnDef, Table},
};

use crate::{m0002_create_allocations::Allocations, runner::MigrationStep};

pub struct Migration;

#[async_trait]
impl MigrationStep for Migration {
    fn name(&self) -> &'static str {
        "m0008_allocation_job_name"
    }

    async fn up(&self, connection: &DatabaseTransaction) -> Result<(), DbErr> {
        connection
            .execute(
                &Table::alter()
                    .table(Allocations::Table)
                    .add_column(ColumnDef::new(SelectedJob::JobName).text().null())
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum SelectedJob {
    JobName,
}
