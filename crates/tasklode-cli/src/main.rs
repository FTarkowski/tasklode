use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "tasklode",
    version,
    about = "Task boards stored as Markdown files in git"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open the board of a repository on http://127.0.0.1
    Serve {
        /// Repository folder containing .tasklode/
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Port on 127.0.0.1 (0 picks a free one)
        #[arg(long, default_value_t = 4280)]
        port: u16,
        /// Refuse every change (show the board without editing)
        #[arg(long)]
        read_only: bool,
    },
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    match Cli::parse().command {
        Command::Serve {
            root,
            port,
            read_only,
        } => tasklode_server::serve(root, port, read_only).await,
    }
}
