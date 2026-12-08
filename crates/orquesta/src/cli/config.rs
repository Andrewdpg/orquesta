//! The configuration and environment commands: workspace, interface, roles, templates, services,
//! providers and project preparation.

use clap::{ArgGroup, Args, Subcommand};

#[derive(Subcommand)]
pub enum PrepareAction {
    /// Proposes an environment for the project.
    Propose {
        #[arg(
            long,
            allow_hyphen_values = true,
            overrides_with = "harness",
            help = "Harness that runs the step: claude, opencode or agy"
        )]
        harness: Option<String>,
        #[arg(
            long,
            allow_hyphen_values = true,
            overrides_with = "model",
            help = "The agent's model; without it, the one in the global config"
        )]
        model: Option<String>,
    },
    /// Tests the preparation proposal.
    Test,
    /// Accepts the on-disk version of the `Dockerfile` and of `services.yaml` (the ones that came with
    /// the repo or were edited by hand). Without `--yes`, it only shows them.
    Accept {
        #[arg(long, help = "Accepts what is shown; without it, it is only shown")]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum WorkspaceAction {
    /// Proposes `workspace.yaml` from the git repos under a folder.
    Init {
        #[arg(
            allow_hyphen_values = true,
            default_value = ".",
            help = "Folder with the repos"
        )]
        dir: String,
        #[arg(
            long,
            allow_hyphen_values = true,
            help = "Name of the workspace; by default, the folder's"
        )]
        name: Option<String>,
        #[arg(long, help = "Writes workspace.yaml; without it, it is only shown")]
        yes: bool,
    },
}

#[derive(Args)]
pub struct Workspace {
    #[command(subcommand)]
    pub action: Option<WorkspaceAction>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "workspace",
        help = "Directory with the workspace.yaml to open; without it, the one in the current folder if it has one. If the server is already running, it opens it there"
    )]
    pub workspace: Option<String>,
    #[arg(
        long,
        overrides_with = "json",
        help = "JSON output for another program"
    )]
    pub json: bool,
}

#[derive(Args)]
pub struct Ui {
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "listen",
        help = "Address and port the UI listens on (default 127.0.0.1:8787)"
    )]
    pub listen: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "port",
        help = "Port the UI listens on"
    )]
    pub port: Option<String>,
    #[arg(long, overrides_with = "no_open", help = "Do not open the browser")]
    pub no_open: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        overrides_with = "workspace",
        help = "Directory with the workspace.yaml to open; without it, the one in the current folder if it has one. If the server is already running, it opens it there"
    )]
    pub workspace: Option<String>,
    #[arg(
        long,
        overrides_with = "read_only",
        help = "Does not allow write actions"
    )]
    pub read_only: bool,
    #[arg(
        long,
        overrides_with = "show_token",
        help = "Shows the orquesta API token and exits"
    )]
    pub show_token: bool,
    #[arg(
        long,
        overrides_with = "require_token",
        help = "Requires token authentication on every /api/* route, even on loopback"
    )]
    pub require_token: bool,
}

#[derive(Args)]
pub struct Roles {
    #[command(subcommand)]
    pub action: Option<RolesAction>,
}

#[derive(Subcommand)]
pub enum RolesAction {
    /// Lists the roles available in the system.
    Available,
    /// Copies a role into the catalog, with its reason.
    Import(RolesImport),
}

#[derive(Args)]
pub struct RolesImport {
    #[arg(allow_hyphen_values = true, help = "Name of the role")]
    pub name: String,
    #[arg(
        long,
        required = true,
        allow_hyphen_values = true,
        overrides_with = "reason",
        help = "Incident that justifies the role"
    )]
    pub reason: String,
    #[arg(
        long,
        overrides_with = "project",
        help = "Install in the project instead of the user"
    )]
    pub project: bool,
}

#[derive(Args)]
pub struct Templates {
    #[command(subcommand)]
    pub action: Option<TemplatesAction>,
}

#[derive(Subcommand)]
pub enum TemplatesAction {
    /// Extracts a template from a structure.
    Extract(Extract),
    /// Confirms an offered template.
    Confirm(Confirm),
}

#[derive(Args)]
#[command(group = ArgGroup::new("origen").required(true).args(["file", "job"]))]
pub struct Extract {
    /// Structure the template comes from.
    #[arg(
        allow_hyphen_values = true,
        conflicts_with_all = ["job", "step"]
    )]
    pub file: Option<String>,
    #[arg(
        long,
        required = true,
        allow_hyphen_values = true,
        overrides_with = "name",
        help = "Name of the template"
    )]
    pub name: String,
    #[arg(
        long,
        overrides_with = "project",
        help = "Save in the project instead of the user"
    )]
    pub project: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        requires = "step",
        conflicts_with = "file",
        overrides_with = "job",
        help = "Approved job the structure comes from"
    )]
    pub job: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        requires = "job",
        conflicts_with = "file",
        overrides_with = "step",
        help = "Approved step of the job"
    )]
    pub step: Option<String>,
}

#[derive(Args)]
pub struct Confirm {
    #[arg(allow_hyphen_values = true, help = "Name of the template")]
    pub name: String,
    #[arg(
        long,
        overrides_with = "project",
        help = "Confirm in the project instead of the user"
    )]
    pub project: bool,
}

#[derive(Args)]
pub struct Services {
    #[command(subcommand)]
    pub action: ServicesAction,
}

#[derive(Args)]
pub struct ServerArgs {
    #[arg(
        long,
        help = "Starts it detached from the terminal, with its output in its log, and returns"
    )]
    pub background: bool,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Address and port it listens on (default 127.0.0.1:8787)"
    )]
    pub listen: Option<String>,
}

#[derive(Subcommand)]
pub enum ServicesAction {
    /// Starts the services.
    Up {
        #[arg(allow_hyphen_values = true, help = "Name of the service")]
        name: Option<String>,
    },
    /// Stops the services.
    Down {
        #[arg(allow_hyphen_values = true, help = "Name of the service")]
        name: Option<String>,
    },
    /// Shows the state of the services.
    State {
        #[arg(allow_hyphen_values = true, help = "Name of the service")]
        name: Option<String>,
    },
    /// Restores the state of the services.
    Restore {
        #[arg(allow_hyphen_values = true, help = "Name of the service")]
        name: Option<String>,
    },
    /// Recreates a service.
    Recreate {
        #[arg(allow_hyphen_values = true, help = "Name of the service")]
        name: String,
    },
}

#[derive(Args)]
pub struct Providers {
    #[command(subcommand)]
    pub action: Option<ProvidersAction>,
}

#[derive(Subcommand)]
pub enum ProvidersAction {
    /// Signs in: the login runs in a container and is kept in the installation's store.
    Connect {
        #[arg(value_parser = ["claude", "opencode", "agy"])]
        harness: String,
        #[arg(long, help = "opencode provider: opencode-go, opencode or openrouter")]
        provider: Option<String>,
    },
    /// Removes the harness's credential from the store.
    Disconnect {
        #[arg(value_parser = ["claude", "opencode", "agy"])]
        harness: String,
    },
    /// Tests the credential with a minimal request.
    Test {
        #[arg(value_parser = ["claude", "opencode", "agy"])]
        harness: String,
    },
    /// Copies this machine's old credential into the store.
    Import {
        #[arg(value_parser = ["claude", "opencode", "agy"])]
        harness: String,
    },
}

#[derive(Args)]
pub struct Init {
    #[command(subcommand)]
    pub what: InitWhat,
}

#[derive(Subcommand)]
pub enum InitWhat {
    /// Writes the Claude configuration.
    Claude {
        #[arg(
            long,
            default_value = ".",
            allow_hyphen_values = true,
            overrides_with = "project",
            help = "Path of the project"
        )]
        project: String,
        #[arg(
            long,
            allow_hyphen_values = true,
            overrides_with = "write",
            help = "File to write the configuration to"
        )]
        write: Option<String>,
    },
}
