use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::people::People;
use crate::service::Service;

const GROUPED_HELP: &str = "\
Get started
  tasklode                 Open the board or set up this repository
  setup --add              Add boards from existing task lists
  service install          Start Tasklode at login

Work with tasks
  list  show  new  edit  move  note  archive  restore

For agents
  next  claim  handoff     See tasklode help agents

Boards and people
  board list|add|rename|move|remove|default
  user list|add|edit|rename|remove|import

Maintenance
  validate  renumber  import  adopt  link  unlink  priority  config
  self-update  serve  setup --undo

More: tasklode help <command> · tasklode help agents
  Use help <command> <subcommand> or <command> --help (also -h).
  Commands without positional arguments also accept <command> help.
  tasklode version         Print the installed version
  tasklode status          Show service and repository status";

pub const AGENT_HELP: &str = include_str!("agents.txt");

#[derive(Parser)]
#[command(
    name = "tasklode",
    version,
    disable_version_flag = true,
    arg(clap::Arg::new("version")
        .short('V')
        .visible_short_alias('v')
        .long("version")
        .help("Print version")
        .action(clap::ArgAction::Version)),
    about = "Task boards stored as Markdown files in git",
    help_template = "{about}\n\n{usage-heading} {usage}{after-help}\n\nOptions:\n{options}",
    after_help = GROUPED_HELP
)]
pub struct Cli {
    /// Repository folder (default: discover from the current directory)
    #[arg(long, global = true, value_name = "DIR")]
    pub root: Option<PathBuf>,
    /// Board ID (task ID commands search all boards by default), or a folder for init
    #[arg(long, global = true, value_name = "ID_OR_FOLDER")]
    pub board: Option<String>,
    /// Print JSON results to stdout and command errors to stderr
    #[arg(long, global = true)]
    pub json: bool,
    /// Attribute writes to a user from users.yml
    #[arg(long = "as", global = true, value_name = "@USER")]
    pub actor: Option<String>,
    /// Print the board URL without opening a browser on startup
    #[arg(long, global = true)]
    pub no_open: bool,
    /// Show service and repository status
    #[arg(long)]
    pub status: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

pub fn with_leaf_help(command: clap::Command) -> clap::Command {
    if command.has_subcommands() {
        return command.mut_subcommands(with_leaf_help);
    }
    if command.get_positionals().next().is_none() {
        return command
            .disable_help_subcommand(true)
            .subcommand_negates_reqs(true)
            .subcommand(clap::Command::new("help").hide(true));
    }
    command
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum BoardLayout {
    One,
    Separate,
}

#[derive(Args, Default)]
pub struct SetupArgs {
    /// Accept setup without prompting
    #[arg(long, conflicts_with = "undo")]
    pub yes: bool,
    /// Source file or notes folder (repeatable)
    #[arg(long, conflicts_with_all = ["undo", "empty"])]
    pub source: Vec<PathBuf>,
    /// Group selected task lists into one board or create separate boards
    #[arg(long, conflicts_with = "undo")]
    pub boards: Option<BoardLayout>,
    /// Use a folder of existing Tasklode files in place
    #[arg(long, conflicts_with_all = ["undo", "add", "empty"])]
    pub existing_folder: Option<PathBuf>,
    /// Create an empty board
    #[arg(long, conflicts_with = "undo")]
    pub empty: bool,
    /// Set up without starting the board server
    #[arg(long, conflicts_with = "undo")]
    pub no_serve: bool,
    /// Register a person ID (repeatable)
    #[arg(long, conflicts_with = "undo")]
    pub person: Vec<String>,
    /// Register an agent ID (repeatable)
    #[arg(long, conflicts_with = "undo")]
    pub agent: Vec<String>,
    /// Mark imported source files as migrated
    #[arg(long, conflicts_with_all = ["undo", "no_mark_migrated"])]
    pub mark_migrated: bool,
    /// Leave imported source files unchanged
    #[arg(long, conflicts_with = "undo")]
    pub no_mark_migrated: bool,
    /// Append boards to an existing configuration
    #[arg(long, conflicts_with = "undo")]
    pub add: bool,
    /// Undo the last setup in this repository
    #[arg(long)]
    pub undo: bool,
    /// Undo even if setup files changed in the meantime
    #[arg(long, requires = "undo")]
    pub force: bool,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(hide = true, help_template = AGENT_HELP)]
    Agents,
    /// Print the installed version
    Version,
    /// Show service and repository status
    Status,
    /// Find a task list and set up a board
    Setup(SetupArgs),
    /// Set up a board in an existing repository
    #[command(after_help = "Example: tasklode init --board notes --prefix TL")]
    Init {
        /// Prefix for new task IDs
        #[arg(long, default_value = "TL")]
        prefix: String,
    },
    /// Add missing task fields to Markdown files in a configured board folder
    #[command(after_help = "Example: tasklode adopt docs/todo --dry-run")]
    Adopt {
        folder: PathBuf,
        /// Preview additions without writing any files
        #[arg(long)]
        dry_run: bool,
        /// Column for files missing a status (default: first column)
        #[arg(long)]
        status: Option<String>,
    },
    /// Create tasks from a local file or Backlog.md directory
    Import {
        file: PathBuf,
        /// Source format
        #[arg(long, value_parser = tasklode_core::ImportFormat::ALL.map(|(name, _)| name))]
        format: String,
        /// Preview the import without writing tasks
        #[arg(long)]
        dry_run: bool,
        /// Override every item's target column
        #[arg(long)]
        status: Option<String>,
    },
    /// List cards in board order
    #[command(after_help = "Example: tasklode list --assignee @anna --json")]
    List(List),
    /// Show a task's fields and Markdown body
    #[command(after_help = "Example: tasklode show TL-2")]
    Show {
        id: String,
        /// Print only the Markdown body
        #[arg(long, conflicts_with = "fields")]
        body_only: bool,
        /// Comma-separated output fields
        #[arg(long)]
        fields: Option<String>,
    },
    /// Add task links or insert a task between a blocker and its dependent
    Link {
        id: String,
        #[command(flatten)]
        links: LinkTargets,
        /// Prerequisite of the inserted task
        #[arg(long, requires = "before", conflicts_with_all = ["blocked_by", "next"])]
        after: Option<String>,
        /// Dependent whose prerequisite is replaced by the inserted task
        #[arg(long, requires = "after")]
        before: Option<String>,
    },
    /// Remove task links
    Unlink {
        id: String,
        #[command(flatten)]
        links: LinkTargets,
    },
    /// Show the highest-priority task in the first eligible column
    #[command(after_help = "Example: tasklode next --claim --as @helper --json")]
    Next {
        /// Claim the selected task as the member supplied with --as
        #[arg(long)]
        claim: bool,
        /// Comma-separated output fields
        #[arg(long)]
        fields: Option<String>,
        #[arg(long)]
        assignee: Option<String>,
        /// Override next.columns with eligible columns in selection order (repeatable)
        #[arg(long, num_args = 1..)]
        status: Vec<String>,
    },
    /// Claim a task atomically as the member supplied with --as
    #[command(after_help = "Example: tasklode claim TL-7 --as @helper")]
    Claim { id: String },
    /// Record a review handoff as the member supplied with --as
    Handoff {
        id: String,
        #[arg(long)]
        done: Vec<String>,
        #[arg(long)]
        checked: Vec<String>,
        #[arg(long)]
        not_checked: Vec<String>,
        #[arg(long)]
        ask: Vec<String>,
        /// Override handoff.status (fallback: the column after the current one)
        #[arg(long)]
        status: Option<String>,
    },
    /// Manage the priorities in config.yml
    #[command(subcommand)]
    Priority(Priority),
    /// Manage the people in users.yml
    #[command(subcommand)]
    User(People),
    /// Edit board settings in config.yml
    #[command(subcommand)]
    Config(BoardConfig),
    /// Manage boards in this repository
    #[command(subcommand)]
    Board(BoardCommand),
    /// Create a task
    #[command(after_help = "Example: tasklode new --title 'Check backups' --tag ops")]
    New(New),
    /// Move a card within or between columns
    #[command(after_help = "Example: tasklode move TL-3 --status review --top")]
    Move {
        id: String,
        /// Target column
        #[arg(long)]
        status: String,
        /// Place before this card in the target column
        #[arg(long, conflicts_with_all = ["top", "bottom"])]
        before: Option<String>,
        /// Place first in the target column
        #[arg(long, conflicts_with = "bottom")]
        top: bool,
        /// Place last in the target column (default)
        #[arg(long)]
        bottom: bool,
    },
    /// Edit specific fields or replace the Markdown body
    #[command(after_help = "Example: tasklode edit TL-2 --no-priority --add-tag tested")]
    Edit(Edit),
    /// Append a timed move or clear all moves
    Schedule {
        id: String,
        /// Date (UTC) or ISO timestamp with Z or offset
        #[arg(long, required_unless_present = "clear")]
        at: Option<String>,
        #[arg(long, required_unless_present = "clear")]
        to: Option<String>,
        /// Move only if still in this column
        #[arg(long)]
        from: Option<String>,
        #[arg(long, conflicts_with_all = ["at", "to", "from"])]
        clear: bool,
    },
    /// Append a dated note to an active task
    #[command(after_help = "Example: tasklode note TL-2 'Checked the logs' --author @anna")]
    Note {
        id: String,
        text: String,
        /// Author ID from users.yml (default: first human or @me)
        #[arg(long)]
        author: Option<String>,
    },
    /// Archive a task in place
    #[command(after_help = "Example: tasklode archive TL-1")]
    Archive { id: String },
    /// Restore an archived task to its column
    #[command(after_help = "Example: tasklode restore TL-1")]
    Restore { id: String },
    /// Repair duplicate task IDs across all configured boards
    Renumber {
        /// Show the proposed changes without writing files
        #[arg(long)]
        dry_run: bool,
    },
    /// Check task files on every configured board
    #[command(after_help = "Example: tasklode validate --json")]
    Validate,
    /// Check for or install a published Tasklode release
    SelfUpdate {
        /// Report the selected release without installing it
        #[arg(long)]
        check: bool,
        /// Leave the running login service on its current version
        #[arg(long)]
        no_restart: bool,
        /// Select a release tag, including an older version
        #[arg(long, value_name = "TAG")]
        version: Option<String>,
    },
    /// Serve task boards on http://tasklode.localhost
    #[command(after_help = "Example: tasklode serve --root examples/demo --read-only")]
    Serve {
        /// Port on 127.0.0.1 (defaults to 4280, 0 picks a free one)
        #[arg(long)]
        port: Option<u16>,
        /// Refuse every change (show the board without editing)
        #[arg(long)]
        read_only: bool,
        /// Serve the user-level repository list
        #[arg(long, conflicts_with = "root")]
        all: bool,
    },
    /// Manage the repository list and the login service
    #[command(subcommand)]
    Service(Service),
}

#[derive(clap::Subcommand)]
pub enum Priority {
    /// List priorities in order
    List,
    /// Add a priority at the end of the list
    Add {
        name: String,
        #[arg(long)]
        color: Option<String>,
        /// Override the default animation for this priority
        #[arg(long)]
        animate: Option<bool>,
    },
    /// Rename a priority and rewrite its assignments
    Rename {
        name: String,
        new_name: String,
        #[arg(long, conflicts_with = "clear_color")]
        color: Option<String>,
        #[arg(long)]
        clear_color: bool,
        /// Override the default animation for this priority
        #[arg(long, conflicts_with = "clear_animation")]
        animate: Option<bool>,
        /// Restore the default animation for this priority
        #[arg(long)]
        clear_animation: bool,
    },
    /// Move a priority one place up or down
    Move {
        name: String,
        #[arg(value_enum)]
        direction: PriorityDirection,
    },
    /// Remove a priority and optionally clear its assignments
    Remove {
        name: String,
        #[arg(long)]
        clear: bool,
    },
}

#[derive(Subcommand)]
pub enum BoardCommand {
    /// List board IDs, folders and open task counts
    List,
    /// Add a board, optionally importing a task list
    #[command(after_help = "Example: tasklode board add nursery --folder boards/nursery")]
    Add {
        id: String,
        #[arg(long)]
        folder: PathBuf,
        #[arg(long, requires = "format")]
        import: Option<PathBuf>,
        #[arg(long, requires = "import", value_parser = tasklode_core::ImportFormat::ALL.map(|(name, _)| name))]
        format: Option<String>,
        #[command(flatten)]
        preview: BoardPreview,
    },
    /// Change a board ID
    #[command(after_help = "Example: tasklode board rename nursery greenhouse --move-folder")]
    Rename {
        old: String,
        new: String,
        /// Also rename the folder when its name matches the old ID
        #[arg(long)]
        move_folder: bool,
        #[command(flatten)]
        preview: BoardPreview,
    },
    /// Move a board folder to a new repository-relative path
    Move {
        id: String,
        path: PathBuf,
        #[command(flatten)]
        preview: BoardPreview,
    },
    /// Remove a board from the configuration
    Remove {
        id: String,
        /// Permanently delete the board folder and all of its contents
        #[arg(long)]
        delete_files: bool,
        #[command(flatten)]
        preview: BoardPreview,
    },
    /// Put a board first and make it the default
    Default {
        id: String,
        #[command(flatten)]
        preview: BoardPreview,
    },
}

#[derive(Args)]
pub struct BoardPreview {
    /// Validate and show the proposed change without writing
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Subcommand)]
pub enum BoardConfig {
    /// Set or clear the project name shown on the board
    Name {
        #[arg(required_unless_present = "clear")]
        name: Option<String>,
        /// Use the repository folder name
        #[arg(long, conflicts_with = "name")]
        clear: bool,
    },
    /// Set the prefix for newly created task IDs
    IdPrefix { prefix: String },
    /// Set the columns skipped by next (no arguments clears the list)
    DoneStatuses { statuses: Vec<String> },
}

#[derive(Clone, clap::ValueEnum)]
pub enum PriorityDirection {
    Up,
    Down,
}

#[derive(Args)]
pub struct LinkTargets {
    /// Hard prerequisites
    #[arg(long, num_args = 1..)]
    pub blocked_by: Vec<String>,
    /// Soft suggestions for subsequent work
    #[arg(long, num_args = 1.., conflicts_with = "blocked_by")]
    pub next: Vec<String>,
}

#[derive(Args)]
pub struct List {
    /// Match any of these columns
    #[arg(long)]
    pub status: Vec<String>,
    /// Match this user ID
    #[arg(long)]
    pub assignee: Option<String>,
    /// Match this tag
    #[arg(long)]
    pub tag: Option<String>,
    /// Match this priority
    #[arg(long)]
    pub priority: Option<String>,
    /// List only archived cards
    #[arg(long)]
    pub archived: bool,
    /// Comma-separated output columns
    #[arg(long)]
    pub fields: Option<String>,
}

#[derive(Args)]
pub struct New {
    #[arg(long)]
    pub title: String,
    /// Initial column (default: first configured column)
    #[arg(long)]
    pub status: Option<String>,
    #[arg(long)]
    pub priority: Option<String>,
    /// Assign a configured area
    #[arg(long)]
    pub area: Option<String>,
    #[arg(long)]
    pub assignee: Vec<String>,
    #[arg(long)]
    pub tag: Vec<String>,
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub due: Option<String>,
    #[command(flatten)]
    pub body: Body,
}

#[derive(Args)]
pub struct Edit {
    pub id: String,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub status: Option<String>,
    /// Assign a configured area
    #[arg(long, conflicts_with = "no_area")]
    pub area: Option<String>,
    /// Clear the area assignment
    #[arg(long)]
    pub no_area: bool,
    #[arg(long, conflicts_with = "no_priority")]
    pub priority: Option<String>,
    /// Remove the priority
    #[arg(long)]
    pub no_priority: bool,
    /// Replace the assignee list (repeatable)
    #[arg(long, conflicts_with = "no_assignees")]
    pub assignee: Option<Vec<String>>,
    /// Clear the assignee list
    #[arg(long)]
    pub no_assignees: bool,
    #[arg(long)]
    pub add_tag: Vec<String>,
    #[arg(long)]
    pub remove_tag: Vec<String>,
    #[arg(long, value_name = "YYYY-MM-DD", conflicts_with = "no_due")]
    pub due: Option<String>,
    /// Remove the due date
    #[arg(long)]
    pub no_due: bool,
    /// Earliest date (UTC) or ISO timestamp for next
    #[arg(long, conflicts_with = "no_start")]
    pub start: Option<String>,
    #[arg(long)]
    pub no_start: bool,
    #[command(flatten)]
    pub body: Body,
    /// Expected version from show --json (default: current version)
    #[arg(long)]
    pub version: Option<String>,
}

#[derive(Args)]
pub struct Body {
    /// Markdown body text
    #[arg(long, value_name = "TEXT", conflicts_with = "body_file")]
    pub body: Option<String>,
    /// Read Markdown from a UTF-8 file or stdin (-)
    #[arg(long, value_name = "PATH")]
    pub body_file: Option<PathBuf>,
}
