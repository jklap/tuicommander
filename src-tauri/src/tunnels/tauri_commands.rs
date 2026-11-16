use std::sync::Arc;

use super::profile::TunnelProfile;
use super::storage::ProfileStore;
use crate::AppState;

#[tauri::command]
pub(crate) fn list_tunnel_profiles(
    state: tauri::State<'_, Arc<AppState>>,
) -> Result<Vec<TunnelProfile>, String> {
    ProfileStore::load_all(&state.data_dir, None).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn save_tunnel_profile(
    state: tauri::State<'_, Arc<AppState>>,
    profile: serde_json::Value,
) -> Result<String, String> {
    super::commands::save_tunnel_profile_impl(&state, profile).map_err(|e| match e {
        super::commands::SaveTunnelProfileError::Validation(msg) => msg,
        super::commands::SaveTunnelProfileError::Storage(msg) => msg,
    })
}

#[tauri::command]
pub(crate) fn delete_tunnel_profile(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    super::commands::delete_tunnel_profile_impl(&state, &id).map_err(|e| match e {
        super::commands::DeleteTunnelProfileError::NotFound => "profile not found".to_string(),
        super::commands::DeleteTunnelProfileError::Storage(msg) => msg,
    })
}

#[tauri::command]
pub(crate) async fn start_tunnel(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
) -> Result<String, String> {
    let profiles = ProfileStore::load_all(&state.data_dir, None).map_err(|e| e.to_string())?;
    let profile = profiles
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "profile not found".to_string())?;
    state.tunnel_manager.start(profile).await
}

#[tauri::command]
pub(crate) fn stop_tunnel(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    state.tunnel_manager.stop(&id)
}

#[tauri::command]
pub(crate) fn list_active_tunnels(
    state: tauri::State<'_, Arc<AppState>>,
) -> Vec<serde_json::Value> {
    state
        .tunnel_manager
        .list()
        .into_iter()
        .map(|(id, status)| {
            serde_json::json!({
                "id": id,
                "status": super::commands::status_to_frontend(&status),
                "started_at": chrono::Utc::now().to_rfc3339(),
            })
        })
        .collect()
}

#[tauri::command]
pub(crate) fn get_tunnel_status(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
) -> Result<serde_json::Value, String> {
    state
        .tunnel_manager
        .get_status(&id)
        .map(|status| {
            serde_json::json!({
                "id": id,
                "status": super::commands::status_to_frontend(&status),
                "started_at": chrono::Utc::now().to_rfc3339(),
            })
        })
        .ok_or_else(|| "tunnel not found".to_string())
}

/// Same outcome as `GET /tunnels/ssh-hosts`: a missing `~/.ssh/config` is an
/// empty list, one that cannot be read or parsed is an error (never a silent
/// `[]` that reads as "you have no hosts"). The error names no path.
#[tauri::command]
pub(crate) fn list_ssh_config_hosts() -> Result<Vec<String>, String> {
    super::commands::load_ssh_config_hosts()
}

#[tauri::command]
pub(crate) fn list_discovered_ssh_hosts() -> Result<super::discovery::DiscoveredHosts, String> {
    super::commands::load_discovered_hosts()
}

#[tauri::command]
pub(crate) async fn probe_discovered_ssh_host(
    target: String,
    port: Option<u16>,
) -> Result<super::commands::SshHostStatus, String> {
    super::commands::probe_discovered_host(&target, port).await
}

#[tauri::command]
pub(crate) async fn probe_ssh_config_hosts() -> Result<Vec<super::commands::SshHostStatus>, String>
{
    super::commands::probe_ssh_config_hosts().await
}

#[tauri::command]
pub(crate) fn get_tunnel_audit(
    state: tauri::State<'_, Arc<AppState>>,
    id: String,
    limit: Option<usize>,
) -> Result<Vec<serde_json::Value>, String> {
    let limit = limit.unwrap_or(20);
    let events = state
        .tunnel_audit
        .lock()
        .query_by_tunnel(&id, limit)
        .map_err(|e| e.to_string())?;

    Ok(events.iter().map(super::commands::audit_row).collect())
}

#[tauri::command]
pub(crate) async fn list_ssh_agent_keys() -> Result<super::commands::SshAgentInfo, String> {
    super::commands::ssh_agent_info().await
}
