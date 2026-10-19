//! Workspace allocation shared by application callers and request adapters.
use crate::AppState;
use std::sync::Arc;

pub(crate) struct WorkspaceError {
    pub invalid_path: bool,
    pub message: String,
}

pub(crate) struct CreatedWorktree {
    pub worktree: crate::state::WorktreeInfo,
    pub path: String,
    /// What the caller needs in order to USE this workspace: the dirty policy
    /// applied, the warm artifacts, and the isolation semantics of the
    /// mechanism it actually got. The only instruction channel there is
    /// (#734-ca73) — there is no enforcement layer behind it.
    pub instructions: serde_json::Value,
    /// The id the caller must use to address this workspace afterwards — removal,
    /// dirtiness and finalize all take an id.
    pub workspace_id: String,
    pub branch: String,
    pub base_commit: String,
    pub creator_session: Option<String>,
}

pub(crate) struct CreateWorktreeOptions {
    pub(crate) base_repo: String,
    pub(crate) branch_name: String,
    pub(crate) base_ref: Option<String>,
    pub(crate) creator_session: Option<String>,
    pub(crate) spawn_session: bool,
    pub(crate) creator_peer: Option<String>,
    pub(crate) create_branch: bool,
}

pub(crate) async fn create_worktree_shared(
    state: &Arc<AppState>,
    options: CreateWorktreeOptions,
) -> Result<CreatedWorktree, WorkspaceError> {
    create_worktree_shared_with_setup(state, options, SetupChainMode::Background)
        .await
        .map(|(created, _)| created)
}

/// Whether [`create_worktree_shared_with_setup`] returns as soon as the
/// workspace exists (interactive callers: the Setup Script outcome arrives as
/// the `worktree-setup-script-completed` event) or only after the whole
/// warm -> file sync -> Setup Script chain has finished.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetupChainMode {
    Background,
    /// Unattended daemon workflows/automations: an agent must never start in
    /// a half-set-up worktree, so the caller waits for the chain and gets the
    /// Setup Script's failure back (user decision, 2026-10-17).
    Wait,
}

/// [`create_worktree_shared`] plus the Setup Script failure, which is only
/// ever `Some` in [`SetupChainMode::Wait`] (in `Background` the chain is still
/// running when this returns).
pub(crate) async fn create_worktree_shared_with_setup(
    state: &Arc<AppState>,
    options: CreateWorktreeOptions,
    setup_mode: SetupChainMode,
) -> Result<(CreatedWorktree, Option<String>), WorkspaceError> {
    let CreateWorktreeOptions {
        base_repo,
        branch_name,
        base_ref,
        creator_session,
        spawn_session,
        creator_peer,
        create_branch,
    } = options;
    crate::launch_service::validation::validate_path_string(&base_repo).map_err(|message| {
        WorkspaceError {
            invalid_path: true,
            message,
        }
    })?;
    // Model provides only branch_name and optionally base_ref (start point).
    // Storage path and strategy come entirely from user config via resolve_worktree_dir_for_repo.
    let config = crate::worktree::WorktreeConfig {
        task_name: branch_name.clone(),
        base_repo: base_repo.clone(),
        branch: Some(branch_name),
        create_branch, // MCP callers pass `true`: the model must not control this
    };
    let worktrees_dir = crate::worktree::resolve_worktree_dir_for_repo(
        std::path::Path::new(&config.base_repo),
        &state.worktrees_dir,
    );
    // `create_workspace` picks the mechanism and degrades rather than failing;
    // for the worktree path it still goes through the stale-recovery wrapper, so
    // MCP clients keep healing automatically when an orphaned directory is
    // sitting where the new one should land. Off-loaded onto spawn_blocking
    // because a clone or a `git worktree add` can take seconds.
    let config_bg = config.clone();
    let worktrees_dir_bg = worktrees_dir.clone();
    let allocation_state = Arc::clone(state);
    let creator_for_allocation = creator_peer.clone();
    let result = match tokio::task::spawn_blocking(move || {
        let (workspace, recycled) = crate::worktree::allocate_workspace_with_creator(
            &allocation_state,
            &worktrees_dir_bg,
            &config_bg,
            base_ref.as_deref(),
            creator_for_allocation.as_deref(),
        )?;
        // Read before setup scripts can commit or switch branches. Both transports
        // report the actual allocation commit, including recycled checkouts.
        let base_commit = crate::worktree::workspace_base_commit(&workspace.path)?;
        Ok::<_, String>((workspace, recycled, base_commit))
    })
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return Err(WorkspaceError {
                invalid_path: false,
                message: format!("task panic: {e}"),
            });
        }
    };
    match result {
        Ok((workspace, recycled, base_commit)) => {
            let wt_path = workspace.path.to_string_lossy().to_string();
            let branch_name = workspace.branch.clone();
            let workspace_id = workspace.workspace_id.clone();
            let warm_token = crate::worktree::begin_warm(&workspace.path);
            // Built before the chain runs: the payload describes what the
            // workspace ARRIVED with (warm still pending), and a script that
            // installs something does not change what was already warm.
            let mut instructions = workspace.instruction_payload_pending();
            instructions["worktree_rename"] = serde_json::json!(recycled);
            state.notify_worktree_created(crate::state::WorktreeCreatedPayload {
                creator_session,
                spawn_session,
                repo_path: base_repo.clone(),
                workspace_id: workspace_id.clone(),
                branch: branch_name.clone(),
                worktree_path: wt_path.clone(),
                kind: workspace.kind,
            });
            // CoW warm -> file sync -> Setup Script, in the background. The
            // chain awaits the warm before the sync touches the destination,
            // and keeps warm_artifacts.status `pending` until the script is
            // done; this returns before any of it finishes, so it carries no
            // setup_script/setup_script_error (the outcome arrives as the
            // dual-emitted worktree-setup-script-completed event). A recycled
            // checkout (#1705) keeps the files it was created with, like the
            // desktop path in worktree.rs: no warm, no file sync.
            let chain = crate::worktree::spawn_worktree_setup_chain(
                state,
                base_repo.clone(),
                branch_name.clone(),
                workspace.path.clone(),
                Some(warm_token),
                recycled.is_some(),
            );
            let setup_failure = match setup_mode {
                SetupChainMode::Background => None,
                SetupChainMode::Wait => match chain.await {
                    Ok(failure) => failure,
                    Err(e) => Some(format!("Setup Script chain panicked: {e}")),
                },
            };
            let created = CreatedWorktree {
                worktree: crate::state::WorktreeInfo {
                    name: workspace
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| branch_name.clone()),
                    path: workspace.path,
                    branch: Some(branch_name.clone()),
                    base_repo: std::path::PathBuf::from(&base_repo),
                },
                path: wt_path,
                instructions,
                workspace_id,
                branch: branch_name,
                base_commit,
                creator_session: creator_peer,
            };
            Ok((created, setup_failure))
        }
        Err(e) => Err(WorkspaceError {
            invalid_path: false,
            message: e,
        }),
    }
}

pub(crate) struct DaemonWorkspace {
    pub path: String,
    pub id: String,
}

pub(crate) async fn create_daemon_worktree(
    state: &Arc<AppState>,
    project: &str,
    branch: &str,
    base_ref: Option<&str>,
) -> Result<DaemonWorkspace, String> {
    // Unattended: wait for the warm -> file sync -> Setup Script chain and fail
    // on a Setup Script failure, so a workflow/automation agent never starts in
    // a half-set-up worktree (interactive creation leaves the chain in the
    // background instead).
    create_worktree_shared_with_setup(
        state,
        CreateWorktreeOptions {
            base_repo: project.into(),
            branch_name: branch.into(),
            base_ref: base_ref.map(str::to_owned),
            creator_session: None,
            spawn_session: false,
            creator_peer: None,
            create_branch: true,
        },
        SetupChainMode::Wait,
    )
    .await
    .map_err(|error| serde_json::json!({"error":error.message}).to_string())
    .and_then(|(created, setup_failure)| {
        if let Some(error) = setup_failure {
            // DEFERRED (2026-10-19) — the worktree (and its warm entry) is left
            // behind when the Setup Script fails: the caller only receives the
            // error string, so a failed workflow/automation run leaves an
            // orphan worktree on disk. Decide whether to remove it here or to
            // surface its path; kept as is on purpose until that is decided.
            return Err(error);
        }
        Ok(DaemonWorkspace {
            path: created.path,
            id: created.workspace_id,
        })
    })
}
