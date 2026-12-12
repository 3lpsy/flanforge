use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[command(subcommand)]
    pub command: UpdateCommand,
}

#[derive(Clone, Debug, Subcommand)]
pub enum UpdateCommand {
    /// Print the running version, the checked release and the last install.
    Status,
    /// Verify one exact signed release for this host without installing it.
    Check(UpdateVersionArgs),
    /// Install one exact signed release, restart into it and wait until it answers.
    Install(UpdateVersionArgs),
}

#[derive(Clone, Debug, Args)]
pub struct UpdateVersionArgs {
    /// The exact release, such as 0.18.0.
    #[arg(long)]
    pub version: String,
    /// Accept a version older than the running one.
    #[arg(long)]
    pub allow_downgrade: bool,
}
