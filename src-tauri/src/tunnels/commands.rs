use std::collections::{BTreeSet, HashMap};
use std::io::BufReader;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde::Serialize;

use super::discovery::{self, ConfigHost, DiscoveredHost, DiscoveredHosts};
use super::profile::TunnelProfile;
use super::storage::ProfileStore;
use crate::AppState;

/// JSON error helper.
fn err_json(status: StatusCode, msg: &str) -> Response {
    (status, Json(serde_json::json!({"error": msg}))).into_response()
}

// ── Profile CRUD ────────────────────────────────────────────

/// State-bearing persistence used by both transports.
pub(crate) fn save_profile(state: &AppState, mut profile: TunnelProfile) -> Result<String, String> {
    profile.validate()?;
    ProfileStore::save(&state.data_dir, &profile).map_err(|e| e.to_string())?;
    crate::settings_changes::publish_change(state, "tunnels", true);
    Ok(profile.id)
}

pub(crate) fn delete_profile(state: &AppState, id: &str) -> Result<bool, String> {
    state.tunnel_manager.stop_if_running(id);
    let removed = ProfileStore::delete(&state.data_dir, None, id).map_err(|e| e.to_string())?;
    if removed {
        crate::settings_changes::publish_change(state, "tunnels", true);
    }
    Ok(removed)
}

/// GET /tunnels/profiles — list all saved profiles.
pub(crate) async fn list_tunnel_profiles(State(state): State<Arc<AppState>>) -> Response {
    match ProfileStore::load_all(&state.data_dir, None) {
        Ok(profiles) => (StatusCode::OK, Json(serde_json::json!(profiles))).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

/// Error from [`save_tunnel_profile_impl`] — kept as two variants (rather
/// than a single `String`) so each transport can map it to its own idiomatic
/// shape: the HTTP route needs a 400 for a validation failure vs. a 500 for
/// a storage failure, while the Tauri command flattens both into one
/// `Result<String, String>`.
#[derive(Debug)]
pub(crate) enum SaveTunnelProfileError {
    /// Bad JSON shape, or `TunnelProfile::validate()` rejected it.
    Validation(String),
    /// `ProfileStore::save` failed (disk I/O).
    Storage(String),
}

/// Shared body of the HTTP `save_tunnel_profile` route and the Tauri
/// `save_tunnel_profile` command (`tauri_commands::save_tunnel_profile`) —
/// mints a fresh UUID for an empty/missing `id` before validating, so both
/// transports agree on "empty id means generate one" instead of one
/// generating a UUID and the other rejecting it as "not a valid UUID" (see
/// this file's test module history: `known_bug_http_save_does_not_generate_an_id_for_an_empty_id`,
/// now fixed). Takes a plain `&Path` rather than `&AppState` since it's the
/// only field either caller needs, and a raw `serde_json::Value` rather than
/// `TunnelProfile` directly so the empty-id check can run before
/// deserialization, exactly like the Tauri command always did.
pub(crate) fn save_tunnel_profile_impl(
    state: &AppState,
    mut profile_json: serde_json::Value,
) -> Result<String, SaveTunnelProfileError> {
    if profile_json
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .is_empty()
    {
        profile_json["id"] = serde_json::Value::String(uuid::Uuid::new_v4().to_string());
    }
    let mut profile: TunnelProfile = serde_json::from_value(profile_json)
        .map_err(|e| SaveTunnelProfileError::Validation(e.to_string()))?;
    profile
        .validate()
        .map_err(SaveTunnelProfileError::Validation)?;
    // Already validated: what `save_profile` can still fail on is storage.
    save_profile(state, profile).map_err(SaveTunnelProfileError::Storage)
}

/// POST /tunnels/profiles — create or update a profile.
pub(crate) async fn save_tunnel_profile(
    State(state): State<Arc<AppState>>,
    Json(profile_json): Json<serde_json::Value>,
) -> Response {
    // Deserialized only to compare against the stored profile; the shared impl below
    // re-parses and validates, so an unparsable body still gets its validation error.
    if let Ok(profile) = serde_json::from_value::<TunnelProfile>(profile_json.clone()) {
        // This route bypasses the settings facade: refuse what the facade gates on owner
        // confirmation (port, auto-connect, forwards) before anything is written.
        let stored = match ProfileStore::load_all(&state.data_dir, None) {
            Ok(profiles) => profiles.into_iter().find(|p| p.id == profile.id),
            Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        }
        .unwrap_or_else(|| TunnelProfile::new("", "", ""));
        if crate::settings::policy::tunnel_profile_requires_confirmation(
            &serde_json::json!(stored),
            &serde_json::json!(profile),
        ) {
            return crate::mcp_http::config_routes::confirmation_required().into_response();
        }
    }
    match save_tunnel_profile_impl(&state, profile_json) {
        Ok(id) => (StatusCode::OK, Json(serde_json::json!({"id": id}))).into_response(),
        Err(SaveTunnelProfileError::Validation(e)) => err_json(StatusCode::BAD_REQUEST, &e),
        Err(SaveTunnelProfileError::Storage(e)) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// Error from [`delete_tunnel_profile_impl`] — see
/// [`SaveTunnelProfileError`]'s doc comment for why this isn't a single
/// `String`: the HTTP route needs a 404 for "not found" vs. a 500 for a real
/// storage failure.
#[derive(Debug)]
pub(crate) enum DeleteTunnelProfileError {
    /// No profile with this id exists (repo or global scope).
    NotFound,
    /// `ProfileStore::delete` failed (disk I/O).
    Storage(String),
}

/// Shared body of the HTTP `delete_tunnel_profile` route and the Tauri
/// `delete_tunnel_profile` command — stops any running tunnel for this
/// profile id, then deletes it, treating "no such profile" as an error on
/// both transports (previously the Tauri command returned `Ok(false)`
/// silently for this case while HTTP returned 404 — see this file's test
/// module history: `known_bug_http_delete_returns_404_for_a_missing_profile`,
/// now fixed by making the Tauri side error too, matching HTTP's existing,
/// more REST-idiomatic behavior).
pub(crate) fn delete_tunnel_profile_impl(
    state: &AppState,
    id: &str,
) -> Result<(), DeleteTunnelProfileError> {
    match delete_profile(state, id) {
        Ok(true) => Ok(()),
        Ok(false) => Err(DeleteTunnelProfileError::NotFound),
        Err(e) => Err(DeleteTunnelProfileError::Storage(e)),
    }
}

/// DELETE /tunnels/profiles/:id — delete a profile, stopping its tunnel if active.
pub(crate) async fn delete_tunnel_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match delete_tunnel_profile_impl(&state, &id) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({"deleted": true}))).into_response(),
        Err(DeleteTunnelProfileError::NotFound) => {
            err_json(StatusCode::NOT_FOUND, "profile not found")
        }
        Err(DeleteTunnelProfileError::Storage(e)) => {
            err_json(StatusCode::INTERNAL_SERVER_ERROR, &e)
        }
    }
}

// ── Tunnel lifecycle ────────────────────────────────────────

/// POST /tunnels/start/:id — load profile from storage and start its tunnel.
pub(crate) async fn start_tunnel(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let profiles = match ProfileStore::load_all(&state.data_dir, None) {
        Ok(p) => p,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };

    let profile = match profiles.into_iter().find(|p| p.id == id) {
        Some(p) => p,
        None => return err_json(StatusCode::NOT_FOUND, "profile not found"),
    };

    let result = state.tunnel_manager.start(profile).await;

    match result {
        Ok(tunnel_id) => {
            (StatusCode::OK, Json(serde_json::json!({"id": tunnel_id}))).into_response()
        }
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// POST /tunnels/stop/:id — stop an active tunnel.
pub(crate) async fn stop_tunnel(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.tunnel_manager.stop(&id) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({"stopped": true}))).into_response(),
        Err(e) => err_json(StatusCode::NOT_FOUND, &e),
    }
}

// ── Status queries ──────────────────────────────────────────

/// GET /tunnels/active — list all running tunnels with status.
pub(crate) async fn list_active_tunnels(State(state): State<Arc<AppState>>) -> Response {
    let list = state.tunnel_manager.list();
    let entries: Vec<serde_json::Value> = list
        .into_iter()
        .map(|(id, status)| {
            serde_json::json!({
                "id": id,
                "status": status_to_frontend(&status),
                "started_at": chrono::Utc::now().to_rfc3339(),
            })
        })
        .collect();
    (StatusCode::OK, Json(serde_json::json!(entries))).into_response()
}

/// GET /tunnels/status/:id — single tunnel status.
pub(crate) async fn get_tunnel_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    match state.tunnel_manager.get_status(&id) {
        Some(status) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "id": id,
                "status": status_to_frontend(&status),
                "started_at": chrono::Utc::now().to_rfc3339(),
            })),
        )
            .into_response(),
        None => err_json(StatusCode::NOT_FOUND, "tunnel not found"),
    }
}

// ── Audit log ───────────────────────────────────────────────

/// One audit event in the shape both transports answer with.
pub(crate) fn audit_row(e: &super::audit::TunnelEvent) -> serde_json::Value {
    serde_json::json!({
        "tunnel_id": e.tunnel_id,
        "timestamp": e.timestamp.to_rfc3339(),
        "kind": e.kind,
        "message": extract_audit_message(&e.detail),
    })
}

fn extract_audit_message(detail: &serde_json::Value) -> Option<String> {
    // Try structured fields first
    if let Some(msg) = detail.get("message").and_then(|v| v.as_str()) {
        return Some(msg.to_string());
    }
    if let Some(msg) = detail.get("reason").and_then(|v| v.as_str()) {
        return Some(msg.to_string());
    }
    // The status callback stores Debug repr: {"status": "Error { message: \"...\" }"}
    if let Some(status_str) = detail.get("status").and_then(|v| v.as_str()) {
        if let Some(start) = status_str.find("message: \"") {
            let rest = &status_str[start + 10..];
            if let Some(end) = rest.find('"') {
                return Some(rest[..end].to_string());
            }
        }
        if let Some(start) = status_str.find("reason: \"") {
            let rest = &status_str[start + 9..];
            if let Some(end) = rest.find('"') {
                return Some(rest[..end].to_string());
            }
        }
        return Some(status_str.to_string());
    }
    // Fallback: stringify non-empty detail
    if !detail.is_null() && detail != &serde_json::json!({}) {
        return Some(detail.to_string());
    }
    None
}

pub(crate) fn status_to_frontend(status: &super::supervisor::TunnelStatus) -> serde_json::Value {
    use super::supervisor::TunnelStatus;
    match status {
        TunnelStatus::Starting => serde_json::json!({"type": "starting"}),
        TunnelStatus::Connected => serde_json::json!({"type": "connected"}),
        TunnelStatus::Reconnecting { attempt, reason } => {
            serde_json::json!({"type": "reconnecting", "attempt": attempt, "reason": reason})
        }
        TunnelStatus::Stopped { reason } => {
            serde_json::json!({"type": "stopped", "reason": reason})
        }
        TunnelStatus::Error { message } => {
            serde_json::json!({"type": "error", "message": message})
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct AuditQuery {
    limit: Option<usize>,
}

/// GET /tunnels/audit/:id — audit log for a tunnel.
pub(crate) async fn get_tunnel_audit(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<AuditQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(20);
    match state.tunnel_audit.lock().query_by_tunnel(&id, limit) {
        Ok(events) => {
            let rows: Vec<_> = events.iter().map(audit_row).collect();
            (StatusCode::OK, Json(serde_json::json!(rows))).into_response()
        }
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

// ── SSH config hosts ────────────────────────────────────────

const SSH_PROBE_CACHE_TTL: Duration = Duration::from_secs(60);
const SSH_PROBE_TIMEOUT: Duration = Duration::from_secs(7);
const SSH_PROBE_CONCURRENCY: usize = 4;
/// Most hosts one bulk probe contacts; the rest of a long config stay unprobed.
const SSH_PROBE_MAX_HOSTS: usize = 64;
/// known_hosts is read up to this size; a longer file is cut at its last full line.
const KNOWN_HOSTS_MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostAuth {
    Shell,
    NoShell,
    AuthFailed,
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SshHostStatus {
    pub(crate) host: String,
    /// With `port`, the identity of the discovered entry this result belongs to.
    pub(crate) target: String,
    pub(crate) port: Option<u16>,
    pub(crate) auth: HostAuth,
}

struct ProbeCacheEntry {
    stored_at: Instant,
    hosts: Vec<DiscoveredHost>,
    statuses: Vec<SshHostStatus>,
}

static SSH_PROBE_CACHE: std::sync::OnceLock<tokio::sync::Mutex<Option<ProbeCacheEntry>>> =
    std::sync::OnceLock::new();

/// What every ssh probe, bulk or single, goes through: one permit pool bounds
/// the processes running at once, and one slot per host lets concurrent
/// probes of that host share a single process.
struct ProbeGate {
    permits: tokio::sync::Semaphore,
    hosts: std::sync::Mutex<HashMap<(String, u16), HostSlot>>,
}

type HostSlot = Arc<tokio::sync::Mutex<Option<(Instant, HostAuth)>>>;

impl ProbeGate {
    fn new(max_running: usize) -> Self {
        Self {
            permits: tokio::sync::Semaphore::new(max_running),
            hosts: Default::default(),
        }
    }

    fn slot(&self, identity: (String, u16)) -> HostSlot {
        self.hosts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(identity)
            .or_default()
            .clone()
    }
}

static SSH_PROBE_GATE: std::sync::LazyLock<ProbeGate> =
    std::sync::LazyLock::new(|| ProbeGate::new(SSH_PROBE_CONCURRENCY));

fn ssh_config_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".ssh").join("config"))
}

pub(crate) fn load_ssh_config_hosts() -> Result<Vec<String>, String> {
    load_ssh_config_hosts_from(ssh_config_path().as_deref())
}

/// The aliases of the SSH config at `path`; no path (no home directory) is
/// an empty list, like a missing file.
fn load_ssh_config_hosts_from(path: Option<&FsPath>) -> Result<Vec<String>, String> {
    match path {
        Some(path) => parse_ssh_config_hosts(path),
        None => Ok(Vec::new()),
    }
}

fn parse_ssh_config_hosts(path: &FsPath) -> Result<Vec<String>, String> {
    Ok(parse_ssh_config_entries(path)?
        .into_iter()
        .map(|entry| entry.alias)
        .collect())
}

fn parse_ssh_config_entries(path: &FsPath) -> Result<Vec<ConfigHost>, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("failed to read SSH config: {error}")),
    };
    let mut reader = BufReader::new(file);
    let config = ssh2_config::SshConfig::default()
        .parse(&mut reader, ssh2_config::ParseRule::ALLOW_UNKNOWN_FIELDS)
        .map_err(|error| format!("failed to parse SSH config: {error}"))?;
    let aliases: BTreeSet<&str> = config
        .get_hosts()
        .iter()
        .flat_map(|host| &host.pattern)
        .filter(|clause| !clause.negated && !discovery::is_wildcard(&clause.pattern))
        .map(|clause| clause.pattern.as_str())
        .collect();
    Ok(aliases
        .into_iter()
        .map(|alias| {
            let params = config.query(alias);
            ConfigHost {
                alias: alias.to_string(),
                hostname: params.host_name,
                user: params.user,
                port: params.port,
            }
        })
        .collect())
}

fn known_hosts_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".ssh").join("known_hosts"))
}

fn read_known_hosts(path: &FsPath) -> Result<discovery::KnownHosts, String> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(error) => return Err(format!("failed to read known_hosts: {error}")),
    };
    let mut bytes = Vec::new();
    file.take(KNOWN_HOSTS_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("failed to read known_hosts: {error}"))?;
    Ok(discovery::parse_known_hosts(&bounded_text(bytes)))
}

/// Lossy text of at most `KNOWN_HOSTS_MAX_BYTES`, cut at the last full line.
/// Empty when the cut has no newline: the only line is incomplete.
fn bounded_text(mut bytes: Vec<u8>) -> String {
    if bytes.len() as u64 > KNOWN_HOSTS_MAX_BYTES {
        bytes.truncate(KNOWN_HOSTS_MAX_BYTES as usize);
        match bytes.iter().rposition(|b| *b == b'\n') {
            Some(last_newline) => bytes.truncate(last_newline + 1),
            None => bytes.clear(),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(crate) fn load_discovered_hosts() -> Result<DiscoveredHosts, String> {
    let config = match ssh_config_path() {
        Some(path) => parse_ssh_config_entries(&path)?,
        None => Vec::new(),
    };
    let known = match known_hosts_path() {
        Some(path) => read_known_hosts(&path)?,
        None => Default::default(),
    };
    Ok(discovery::merge_discovered(config, known))
}

/// GET /tunnels/ssh-hosts/discovered — config aliases plus known_hosts names.
pub(crate) async fn list_discovered_ssh_hosts_http() -> Response {
    match load_discovered_hosts() {
        Ok(discovered) => (StatusCode::OK, Json(serde_json::json!(discovered))).into_response(),
        Err(error) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &error),
    }
}

/// GET /tunnels/ssh-hosts — parse ~/.ssh/config and return host aliases.
pub(crate) async fn list_ssh_config_hosts() -> Response {
    list_ssh_config_hosts_from(ssh_config_path().as_deref())
}

/// The body of [`list_ssh_config_hosts`] for an explicit config path, so
/// tests can serve a fixture instead of the real `~/.ssh/config`. A missing
/// file is `200 []`; a file that cannot be read or parsed is a 500.
fn list_ssh_config_hosts_from(path: Option<&FsPath>) -> Response {
    match load_ssh_config_hosts_from(path) {
        Ok(hosts) => (StatusCode::OK, Json(serde_json::json!(hosts))).into_response(),
        Err(error) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &error),
    }
}

pub(crate) async fn probe_ssh_config_hosts_http() -> Response {
    match probe_ssh_config_hosts().await {
        Ok(statuses) => (StatusCode::OK, Json(serde_json::json!(statuses))).into_response(),
        Err(error) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &error),
    }
}

/// Bulk probe: the `~/.ssh/config` aliases only. known_hosts names are probed
/// one at a time, on request (`probe_discovered_host`).
pub(crate) async fn probe_ssh_config_hosts() -> Result<Vec<SshHostStatus>, String> {
    let config = match ssh_config_path() {
        Some(path) => parse_ssh_config_entries(&path)?,
        None => Vec::new(),
    };
    let mut hosts = discovery::merge_discovered(config, Default::default()).hosts;
    hosts.truncate(SSH_PROBE_MAX_HOSTS);
    let cache = SSH_PROBE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    probe_cached(cache, hosts, FsPath::new("ssh"), SSH_PROBE_TIMEOUT).await
}

#[derive(Deserialize)]
pub(crate) struct ProbeHostRequest {
    pub(crate) target: String,
    pub(crate) port: Option<u16>,
}

/// Probe one discovered entry, identified by (target, port). Only entries the
/// discovery list itself yields are contacted, never a caller-supplied name.
/// A manual probe always asks ssh again; it only joins a probe of the same
/// host that is already running.
pub(crate) async fn probe_discovered_host(
    target: &str,
    port: Option<u16>,
) -> Result<SshHostStatus, String> {
    let discovered = load_discovered_hosts()?;
    probe_listed_host(
        &SSH_PROBE_GATE,
        discovered.hosts,
        target,
        port,
        FsPath::new("ssh"),
        SSH_PROBE_TIMEOUT,
    )
    .await
}

async fn probe_listed_host(
    gate: &ProbeGate,
    listed: Vec<DiscoveredHost>,
    target: &str,
    port: Option<u16>,
    binary: &FsPath,
    timeout: Duration,
) -> Result<SshHostStatus, String> {
    let wanted = (target.to_ascii_lowercase(), port.unwrap_or(22));
    let host = listed
        .into_iter()
        .find(|host| host.identity() == wanted)
        .ok_or_else(|| "host is not in the discovered list".to_string())?;
    let auth = probe_host_gated(gate, &host, binary, timeout).await;
    Ok(status_of(host, auth))
}

/// POST /tunnels/ssh-hosts/probe — probe one discovered host.
pub(crate) async fn probe_discovered_host_http(Json(request): Json<ProbeHostRequest>) -> Response {
    match probe_discovered_host(&request.target, request.port).await {
        Ok(status) => (StatusCode::OK, Json(serde_json::json!(status))).into_response(),
        Err(error) => err_json(StatusCode::NOT_FOUND, &error),
    }
}

fn status_of(host: DiscoveredHost, auth: HostAuth) -> SshHostStatus {
    SshHostStatus {
        host: host.host,
        target: host.target,
        port: host.port,
        auth,
    }
}

/// The cache lock is held only to read and to store, never across `ssh`.
async fn probe_cached(
    cache: &tokio::sync::Mutex<Option<ProbeCacheEntry>>,
    hosts: Vec<DiscoveredHost>,
    binary: &FsPath,
    timeout: Duration,
) -> Result<Vec<SshHostStatus>, String> {
    probe_cached_with(&SSH_PROBE_GATE, cache, hosts, binary, timeout).await
}

async fn probe_cached_with(
    gate: &ProbeGate,
    cache: &tokio::sync::Mutex<Option<ProbeCacheEntry>>,
    hosts: Vec<DiscoveredHost>,
    binary: &FsPath,
    timeout: Duration,
) -> Result<Vec<SshHostStatus>, String> {
    if let Some(entry) = cache.lock().await.as_ref()
        && entry.hosts == hosts
        && entry.stored_at.elapsed() < SSH_PROBE_CACHE_TTL
    {
        return Ok(entry.statuses.clone());
    }
    let statuses = probe_hosts_with_gate(gate, hosts.clone(), binary, timeout).await;
    *cache.lock().await = Some(ProbeCacheEntry {
        stored_at: Instant::now(),
        hosts,
        statuses: statuses.clone(),
    });
    Ok(statuses)
}

async fn probe_hosts_with_gate(
    gate: &ProbeGate,
    hosts: Vec<DiscoveredHost>,
    binary: &FsPath,
    timeout: Duration,
) -> Vec<SshHostStatus> {
    use futures_util::StreamExt;
    futures_util::stream::iter(hosts.into_iter().map(|host| async move {
        let auth = probe_host_gated(gate, &host, binary, timeout).await;
        status_of(host, auth)
    }))
    .buffer_unordered(SSH_PROBE_CONCURRENCY)
    .collect()
    .await
}

/// `host_key_policy` is the `StrictHostKeyChecking` value. The host follows
/// `--` so a name that starts with `-` can never be read as an option.
fn probe_args(host: &str, port: Option<u16>, host_key_policy: &str) -> Vec<String> {
    let mut args = vec![
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=5".into(),
        "-o".into(),
        format!("StrictHostKeyChecking={host_key_policy}"),
    ];
    if let Some(port) = port {
        args.push("-p".into());
        args.push(port.to_string());
    }
    args.push("--".into());
    args.push(host.to_string());
    args.push("true".into());
    args
}

/// Probes that overlap on one host share the result of the first; a probe
/// that starts after it finished runs ssh again.
async fn probe_host_gated(
    gate: &ProbeGate,
    host: &DiscoveredHost,
    binary: &FsPath,
    timeout: Duration,
) -> HostAuth {
    let requested = Instant::now();
    let slot = gate.slot(host.identity());
    let mut last = slot.lock().await;
    if let Some((finished, auth)) = *last
        && finished >= requested
    {
        return auth;
    }
    let auth = run_probe(gate, host, binary, timeout).await;
    *last = Some((Instant::now(), auth));
    auth
}

/// A known_hosts entry is already trusted, so a changed key must fail rather
/// than be accepted; a config alias keeps the original `accept-new`.
async fn run_probe(
    gate: &ProbeGate,
    host: &DiscoveredHost,
    binary: &FsPath,
    timeout: Duration,
) -> HostAuth {
    let policy = match host.source {
        discovery::HostSource::KnownHosts => "yes",
        discovery::HostSource::Config => "accept-new",
    };
    let Ok(_permit) = gate.permits.acquire().await else {
        return HostAuth::Unreachable;
    };
    let mut command = tuic_ipc::process::background_tokio_command(binary);
    command.args(probe_args(&host.host, host.probe_port(), policy));
    // The shared one-shot runner, not `kill_on_drop`: that ends only the
    // direct ssh, orphaning a `ProxyCommand` child on a timeout or a dropped
    // request. This one spawns a process group, kills the group on timeout
    // (bounded grace, then SIGKILL, then a bounded reap) and on drop.
    let Ok(output) = super::exec::run_bounded_command(command, timeout).await else {
        return HostAuth::Unreachable;
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    classify_probe(output.status.success(), &stdout, &stderr)
}

fn classify_probe(success: bool, stdout: &str, stderr: &str) -> HostAuth {
    if success {
        return HostAuth::Shell;
    }
    let message = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    if message.contains("does not provide shell access")
        || message.contains("shell access is disabled")
    {
        HostAuth::NoShell
    } else if matches!(
        super::classifier::classify_exit(stderr, Some(255)),
        super::classifier::ExitReason::AuthFailed
    ) {
        HostAuth::AuthFailed
    } else {
        HostAuth::Unreachable
    }
}

// ── SSH agent keys ──────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AgentKey {
    pub fingerprint: String,
    pub comment: String,
    pub key_type: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SshAgentInfo {
    pub keys: Vec<AgentKey>,
    pub agent_type: String,
}

fn detect_agent_type() -> String {
    let sock = std::env::var("SSH_AUTH_SOCK").unwrap_or_default();

    if sock.contains("1password") || sock.contains("2BUA8C4S2C") {
        return "1Password".to_string();
    }
    if sock.contains("secretive") {
        return "Secretive".to_string();
    }
    if sock.contains("gpg") || sock.contains("gnupg") {
        return "GPG Agent".to_string();
    }

    // 1Password socket exists but isn't the active SSH_AUTH_SOCK
    if let Some(home) = dirs::home_dir() {
        let op_sock = home.join("Library/Group Containers/2BUA8C4S2C.com.1password/t/agent.sock");
        if op_sock.exists() {
            return "SSH Agent (1Password available)".to_string();
        }
    }

    if sock.is_empty() {
        "Not available".to_string()
    } else {
        "SSH Agent".to_string()
    }
}

pub(crate) async fn ssh_agent_info() -> Result<SshAgentInfo, String> {
    let agent_type = detect_agent_type();

    let output = tuic_ipc::process::background_tokio_command("ssh-add")
        .arg("-l")
        .output()
        .await
        .map_err(|e| format!("failed to run ssh-add: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("no identities") || output.status.code() == Some(1) {
            return Ok(SshAgentInfo {
                keys: Vec::new(),
                agent_type,
            });
        }
        return Err(format!("ssh-add failed: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let keys = stdout
        .lines()
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(4, ' ').collect();
            if parts.len() >= 3 {
                Some(AgentKey {
                    fingerprint: parts[1].to_string(),
                    comment: parts[2].to_string(),
                    key_type: parts
                        .get(3)
                        .map(|s| s.trim_matches(|c| c == '(' || c == ')').to_string())
                        .unwrap_or_default(),
                })
            } else {
                None
            }
        })
        .collect();

    Ok(SshAgentInfo { keys, agent_type })
}

/// GET /tunnels/agent-keys — same `SshAgentInfo` shape as the IPC command.
pub(crate) async fn list_agent_keys() -> Response {
    match ssh_agent_info().await {
        Ok(info) => (StatusCode::OK, Json(serde_json::json!(info))).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_host(name: &str) -> DiscoveredHost {
        DiscoveredHost {
            host: name.to_string(),
            target: name.to_string(),
            user: None,
            port: None,
            source: discovery::HostSource::Config,
        }
    }

    async fn probe_host_with_binary(
        host: &DiscoveredHost,
        binary: &FsPath,
        timeout: Duration,
    ) -> HostAuth {
        probe_host_gated(
            &ProbeGate::new(SSH_PROBE_CONCURRENCY),
            host,
            binary,
            timeout,
        )
        .await
    }

    fn spawn_count(script: &FsPath) -> usize {
        std::fs::read_to_string(format!("{}.log", script.display()))
            .map(|log| log.lines().count())
            .unwrap_or(0)
    }

    /// Catches: concurrent probes of one host (two clicks, or a bulk probe and
    /// a click) each spawning their own ssh.
    #[tokio::test]
    async fn overlapping_probes_of_one_host_spawn_one_ssh() {
        let counter = crate::test_support::fake_ssh_script(
            "ssh-hosts-single-flight",
            "echo x >> \"$0.log\"; sleep 1; exit 0",
            "echo x>> \"%~f0.log\"\r\nping -n 3 127.0.0.1 >nul\r\nexit /b 0",
        );
        let _ = std::fs::remove_file(format!("{}.log", counter.display()));
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let cache = tokio::sync::Mutex::new(None);
        let listed = vec![config_host("one")];
        let timeout = Duration::from_secs(5);
        let (a, b, bulk) = tokio::join!(
            probe_listed_host(&gate, listed.clone(), "one", None, &counter, timeout),
            probe_listed_host(&gate, listed.clone(), "ONE", None, &counter, timeout),
            probe_cached_with(&gate, &cache, listed.clone(), &counter, timeout),
        );
        assert_eq!(a.unwrap().auth, HostAuth::Shell);
        assert_eq!(b.unwrap().auth, HostAuth::Shell);
        assert_eq!(bulk.unwrap()[0].auth, HostAuth::Shell);
        assert_eq!(spawn_count(&counter), 1);
    }

    /// Catches: no ceiling on running ssh processes; the gate's permit count
    /// must hold across bulk and single probes of different hosts.
    #[tokio::test]
    async fn no_more_probes_run_at_once_than_the_gate_allows() {
        // cmd append redirections are not a concurrent event log. Lock only
        // each write, leaving the wait outside the lock so probes can overlap.
        let tracker = crate::test_support::fake_ssh_script(
            "ssh-hosts-permits",
            "echo + >> \"$0.log\"; sleep 1; echo - >> \"$0.log\"; exit 0",
            &format!(
                r#"call :record +
if errorlevel 1 exit /b 1
{ping} -n 3 127.0.0.1 >nul
if errorlevel 1 exit /b 1
call :record -
exit /b %errorlevel%
:record
mkdir "%~f0.lock" 2>nul
if errorlevel 1 (
    {ping} -n 2 127.0.0.1 >nul
    if errorlevel 1 exit /b 1
    goto record
)
>> "%~f0.log" echo %1
set "record_status=%errorlevel%"
rmdir "%~f0.lock"
if errorlevel 1 exit /b 1
exit /b %record_status%"#,
                ping = crate::test_support::system32_exe("ping.exe"),
            ),
        );
        let _ = std::fs::remove_file(format!("{}.log", tracker.display()));
        let _ = std::fs::remove_dir(format!("{}.lock", tracker.display()));
        let gate = ProbeGate::new(2);
        let listed: Vec<DiscoveredHost> = (0..4).map(|i| config_host(&format!("h{i}"))).collect();
        let timeout = Duration::from_secs(10);
        let bulk = probe_hosts_with_gate(&gate, listed[..3].to_vec(), &tracker, timeout);
        let single = probe_listed_host(&gate, listed.clone(), "h3", None, &tracker, timeout);
        let (statuses, single) = tokio::join!(bulk, single);
        assert!(statuses.iter().all(|s| s.auth == HostAuth::Shell));
        assert_eq!(single.unwrap().auth, HostAuth::Shell);
        let (mut running, mut peak) = (0i32, 0i32);
        for line in std::fs::read_to_string(format!("{}.log", tracker.display()))
            .unwrap()
            .lines()
        {
            running += match line.trim() {
                "+" => 1,
                "-" => -1,
                other => panic!("unexpected probe event: {other:?}"),
            };
            assert!(running >= 0, "a probe ended without a recorded start");
            peak = peak.max(running);
        }
        assert_eq!(
            spawn_count(&tracker),
            8,
            "4 hosts, one start and one end each"
        );
        assert_eq!(running, 0, "every started probe must end");
        assert_eq!(peak, 2, "peak concurrent ssh processes");
    }

    /// Catches: a failed probe being replayed from memory, so after the
    /// network is fixed a manual probe still shows the stale failure.
    #[tokio::test]
    async fn a_manual_probe_asks_ssh_again_after_a_failure() {
        let down = crate::test_support::fake_ssh_script(
            "ssh-hosts-manual-down",
            "echo 'ssh: connect to host x port 22: Connection refused' >&2; exit 255",
            "echo ssh: connect to host x port 22: Connection refused 1>&2& exit /b 255",
        );
        let up = crate::test_support::fake_ssh_script("ssh-hosts-manual-up", "exit 0", "exit /b 0");
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let listed = vec![config_host("flaky")];
        let timeout = Duration::from_secs(5);
        let first = probe_listed_host(&gate, listed.clone(), "flaky", None, &down, timeout)
            .await
            .unwrap();
        let second = probe_listed_host(&gate, listed, "flaky", None, &up, timeout)
            .await
            .unwrap();
        assert_eq!(first.auth, HostAuth::Unreachable);
        assert_eq!(second.auth, HostAuth::Shell);
    }

    /// Catches: the single probe contacting a caller-supplied name that the
    /// discovery list does not contain.
    #[tokio::test]
    async fn a_probe_for_an_unlisted_host_spawns_nothing() {
        let counter = crate::test_support::fake_ssh_script(
            "ssh-hosts-unlisted",
            "echo x >> \"$0.log\"; exit 0",
            "echo x>> \"%~f0.log\"\r\nexit /b 0",
        );
        let _ = std::fs::remove_file(format!("{}.log", counter.display()));
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let result = probe_listed_host(
            &gate,
            vec![config_host("known")],
            "other",
            None,
            &counter,
            Duration::from_secs(2),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(spawn_count(&counter), 0);
    }
    #[test]
    fn ssh_hosts_are_deduplicated_and_wildcards_are_omitted() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::write(
            &config,
            "Host alpha beta\n  HostName example.test\nHost alpha\n  User boss\nHost * !internal\n  ServerAliveInterval 10\n",
        )
        .unwrap();

        assert_eq!(
            parse_ssh_config_hosts(&config).unwrap(),
            vec!["alpha".to_string(), "beta".to_string()]
        );
    }

    #[test]
    fn ssh_hosts_probe_uses_the_noninteractive_bounded_command() {
        assert_eq!(
            probe_args("vps", None, "accept-new"),
            vec![
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=5",
                "-o",
                "StrictHostKeyChecking=accept-new",
                "--",
                "vps",
                "true",
            ]
        );
    }

    #[tokio::test]
    async fn ssh_hosts_probe_classifies_shell_no_shell_auth_and_timeout() {
        let shell = crate::test_support::fake_ssh_script("ssh-hosts-shell", "exit 0", "exit /b 0");
        let no_shell = crate::test_support::fake_ssh_script(
            "ssh-hosts-no-shell",
            "echo 'This service does not provide shell access.' >&2; exit 1",
            "echo This service does not provide shell access. 1>&2& exit /b 1",
        );
        let auth = crate::test_support::fake_ssh_script(
            "ssh-hosts-auth",
            "echo 'Permission denied (publickey).' >&2; exit 255",
            "echo Permission denied (publickey). 1>&2& exit /b 255",
        );
        let timeout = crate::test_support::fake_ssh_script(
            "ssh-hosts-timeout",
            "sleep 2",
            "ping -n 3 127.0.0.1 >nul",
        );

        assert_eq!(
            probe_host_with_binary(&config_host("host"), &shell, Duration::from_secs(1)).await,
            HostAuth::Shell
        );
        assert_eq!(
            probe_host_with_binary(&config_host("host"), &no_shell, Duration::from_secs(1)).await,
            HostAuth::NoShell
        );
        assert_eq!(
            probe_host_with_binary(&config_host("host"), &auth, Duration::from_secs(1)).await,
            HostAuth::AuthFailed
        );
        assert_eq!(
            probe_host_with_binary(&config_host("host"), &timeout, Duration::from_millis(50)).await,
            HostAuth::Unreachable
        );
    }

    #[tokio::test]
    async fn ssh_hosts_probe_cache_reuses_results_for_sixty_seconds() {
        let cache = tokio::sync::Mutex::new(None);
        let shell =
            crate::test_support::fake_ssh_script("ssh-hosts-cache-shell", "exit 0", "exit /b 0");
        let auth = crate::test_support::fake_ssh_script(
            "ssh-hosts-cache-auth",
            "echo 'Permission denied' >&2; exit 255",
            "echo Permission denied 1>&2& exit /b 255",
        );
        let hosts = vec![config_host("cached")];

        let first = probe_cached(&cache, hosts.clone(), &shell, Duration::from_secs(1))
            .await
            .unwrap();
        let second = probe_cached(&cache, hosts, &auth, Duration::from_secs(1))
            .await
            .unwrap();

        assert_eq!(first[0].auth, HostAuth::Shell);
        assert_eq!(second, first, "fresh cache must skip the second process");
    }

    /// Catches: a known_hosts entry probed with `accept-new` (a changed key
    /// accepted for a host that is already trusted) or without its `-p` port.
    #[tokio::test]
    async fn a_known_hosts_probe_is_strict_and_carries_its_port() {
        let recorder = crate::test_support::fake_ssh_script(
            "ssh-hosts-known-strict",
            "printf '%s\\n' \"$*\" > \"$0.log\"; exit 0",
            "echo %* > \"%~f0.log\"\r\nexit /b 0",
        );
        let _ = std::fs::remove_file(format!("{}.log", recorder.display()));
        let host = DiscoveredHost {
            host: "10.0.0.5".into(),
            target: "10.0.0.5".into(),
            user: None,
            port: Some(2222),
            source: discovery::HostSource::KnownHosts,
        };
        probe_host_with_binary(&host, &recorder, Duration::from_secs(2)).await;
        let log = std::fs::read_to_string(format!("{}.log", recorder.display())).unwrap();
        assert!(log.contains("StrictHostKeyChecking=yes"), "{log}");
        assert!(!log.contains("accept-new"), "{log}");
        assert!(log.contains("-p 2222 -- 10.0.0.5"), "{log}");
    }

    /// Catches: the probe cache mutex held across the ssh processes, so a
    /// second request waits for every host of the first.
    #[tokio::test]
    async fn the_probe_cache_lock_is_free_while_ssh_runs() {
        let cache = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let slow = crate::test_support::fake_ssh_script(
            "ssh-hosts-lock-slow",
            "sleep 1; exit 0",
            "ping -n 3 127.0.0.1 >nul",
        );
        let running = tokio::spawn({
            let cache = cache.clone();
            async move {
                probe_cached(
                    &cache,
                    vec![config_host("slow")],
                    &slow,
                    Duration::from_secs(5),
                )
                .await
            }
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            cache.try_lock().is_ok(),
            "cache locked while ssh is running"
        );
        running.await.unwrap().unwrap();
    }

    /// Catches: an unbounded known_hosts read; a file over the cap must be cut
    /// at its last full line, never mid-name.
    #[test]
    fn an_oversized_known_hosts_is_cut_at_a_full_line() {
        let line = "h.example ssh-rsa AAAA\n";
        let count = (KNOWN_HOSTS_MAX_BYTES as usize / line.len()) + 10;
        let bytes = line.repeat(count).into_bytes();
        let text = bounded_text(bytes);
        assert!(text.len() as u64 <= KNOWN_HOSTS_MAX_BYTES);
        assert!(text.ends_with('\n'));
    }
}

#[cfg(test)]
mod hostile_probe_tests {
    use super::*;

    /// Catches: a host name starting with `-` (from an ssh config alias) being
    /// passed to `ssh` as an option because no `--` precedes it.
    #[test]
    fn probe_args_cannot_let_a_host_become_an_option() {
        let args = probe_args("-oProxyCommand=evil", None, "yes");
        let host_at = args
            .iter()
            .position(|a| a == "-oProxyCommand=evil")
            .unwrap();
        assert_eq!(args[host_at - 1], "--", "host must follow `--`: {args:?}");
    }
}

#[cfg(test)]
mod critic_r3_tests {
    use super::*;

    /// Catches: a file over the cap with no newline in its first
    /// `KNOWN_HOSTS_MAX_BYTES` handed to the parser cut mid-name.
    #[test]
    fn an_oversized_known_hosts_without_a_newline_yields_no_partial_line() {
        let bytes = vec![b'a'; KNOWN_HOSTS_MAX_BYTES as usize + 10];
        assert_eq!(bounded_text(bytes), "");
    }

    /// Catches: the cache lock released across ssh with no single-flight, so two
    /// concurrent bulk probes of the same hosts each spawn every ssh process.
    #[tokio::test]
    async fn concurrent_bulk_probes_spawn_each_host_once() {
        let counter = crate::test_support::fake_ssh_script(
            "ssh-hosts-critic-r3-count",
            "echo x >> \"$0.log\"; sleep 1; exit 0",
            "echo x>> \"%~f0.log\"\r\nping -n 3 127.0.0.1 >nul\r\nexit /b 0",
        );
        let _ = std::fs::remove_file(format!("{}.log", counter.display()));
        let cache = tokio::sync::Mutex::new(None);
        let hosts = vec![DiscoveredHost {
            host: "one".to_string(),
            target: "one".to_string(),
            user: None,
            port: None,
            source: discovery::HostSource::Config,
        }];
        let (a, b) = tokio::join!(
            probe_cached(&cache, hosts.clone(), &counter, Duration::from_secs(5)),
            probe_cached(&cache, hosts.clone(), &counter, Duration::from_secs(5)),
        );
        a.unwrap();
        b.unwrap();
        let runs = std::fs::read_to_string(format!("{}.log", counter.display()))
            .unwrap()
            .lines()
            .count();
        assert_eq!(runs, 1, "ssh spawned {runs} times for one host");
    }
}

#[cfg(test)]
mod critic_round6_tests {
    use super::*;

    fn host(name: &str, port: Option<u16>, source: discovery::HostSource) -> DiscoveredHost {
        DiscoveredHost {
            host: name.to_string(),
            target: name.to_string(),
            user: None,
            port,
            source,
        }
    }

    fn config_host(name: &str) -> DiscoveredHost {
        host(name, None, discovery::HostSource::Config)
    }

    fn counting_script(name: &str, sleep_secs: u32) -> PathBuf {
        // cmd append redirections can lose a record when both ports spawn at once.
        // Serialize only the append, so the SSH processes still overlap.
        let script = crate::test_support::fake_ssh_script(
            name,
            &format!("echo x >> \"$0.log\"; sleep {sleep_secs}; exit 0"),
            &format!(
                r#"call :record
if errorlevel 1 exit /b 1
{ping} -n {pings} 127.0.0.1 >nul
exit /b %errorlevel%
:record
mkdir "%~f0.lock" 2>nul
if errorlevel 1 (
    {ping} -n 2 127.0.0.1 >nul
    if errorlevel 1 exit /b 1
    goto record
)
>> "%~f0.log" echo x
set "record_status=%errorlevel%"
rmdir "%~f0.lock"
if errorlevel 1 exit /b 1
exit /b %record_status%"#,
                ping = crate::test_support::system32_exe("ping.exe"),
                pings = sleep_secs + 1,
            ),
        );
        let _ = std::fs::remove_file(format!("{}.log", script.display()));
        let _ = std::fs::remove_dir(format!("{}.lock", script.display()));
        script
    }

    fn spawns(script: &FsPath) -> usize {
        std::fs::read_to_string(format!("{}.log", script.display()))
            .map(|log| log.lines().count())
            .unwrap_or(0)
    }

    /// Catches: the manual probe reading the bulk cache again, so a click on
    /// "Probe" replays a failure the bulk list cached up to a minute ago.
    #[tokio::test]
    async fn a_manual_probe_ignores_a_fresh_bulk_cache_entry() {
        let down = crate::test_support::fake_ssh_script(
            "ssh-r6-cache-down",
            "echo 'ssh: connect to host x port 22: Connection refused' >&2; exit 255",
            "echo ssh: connect to host x port 22: Connection refused 1>&2& exit /b 255",
        );
        let up = counting_script("ssh-r6-cache-up", 0);
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let cache = tokio::sync::Mutex::new(None);
        let listed = vec![config_host("cached")];
        let timeout = Duration::from_secs(5);
        let bulk = probe_cached_with(&gate, &cache, listed.clone(), &down, timeout)
            .await
            .unwrap();
        assert_eq!(bulk[0].auth, HostAuth::Unreachable);
        let manual = probe_listed_host(&gate, listed, "cached", None, &up, timeout)
            .await
            .unwrap();
        assert_eq!(manual.auth, HostAuth::Shell);
        assert_eq!(spawns(&up), 1);
    }

    /// Catches: the per-host slot replaying a finished probe to a bulk probe
    /// that started later, so the list shows a result older than its request.
    #[tokio::test]
    async fn a_bulk_probe_started_after_a_manual_one_finished_asks_ssh_again() {
        let up = crate::test_support::fake_ssh_script("ssh-r6-after-up", "exit 0", "exit /b 0");
        let down = crate::test_support::fake_ssh_script(
            "ssh-r6-after-down",
            "echo 'ssh: connect to host x port 22: Connection refused' >&2; exit 255",
            "echo ssh: connect to host x port 22: Connection refused 1>&2& exit /b 255",
        );
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let listed = vec![config_host("later")];
        let timeout = Duration::from_secs(5);
        let manual = probe_listed_host(&gate, listed.clone(), "later", None, &up, timeout)
            .await
            .unwrap();
        assert_eq!(manual.auth, HostAuth::Shell);
        let bulk = probe_hosts_with_gate(&gate, listed, &down, timeout).await;
        assert_eq!(bulk[0].auth, HostAuth::Unreachable);
    }

    /// Catches: the single-flight slot keyed by target alone, so two ports of
    /// one machine share one ssh and one of them reports the other's result.
    #[tokio::test]
    async fn probes_of_one_target_on_different_ports_each_spawn_ssh() {
        let counter = counting_script("ssh-r6-ports", 1);
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let listed = vec![
            host("box", Some(22), discovery::HostSource::KnownHosts),
            host("box", Some(2222), discovery::HostSource::KnownHosts),
        ];
        let timeout = Duration::from_secs(5);
        let (a, b) = tokio::join!(
            probe_listed_host(&gate, listed.clone(), "box", Some(22), &counter, timeout),
            probe_listed_host(&gate, listed.clone(), "box", Some(2222), &counter, timeout),
        );
        assert_eq!(a.unwrap().auth, HostAuth::Shell);
        assert_eq!(b.unwrap().auth, HostAuth::Shell);
        assert_eq!(spawns(&counter), 2);
    }

    /// Catches: a request name compared to a mixed-case listed target without
    /// lowercasing both sides, so "Prod.Example.com" is rejected as unlisted.
    #[tokio::test]
    async fn a_mixed_case_listed_target_is_found_by_any_case_variant() {
        let up = crate::test_support::fake_ssh_script("ssh-r6-case", "exit 0", "exit /b 0");
        let gate = ProbeGate::new(SSH_PROBE_CONCURRENCY);
        let listed = vec![host(
            "Prod.Example.com",
            None,
            discovery::HostSource::KnownHosts,
        )];
        for variant in ["Prod.Example.com", "prod.example.com", "PROD.EXAMPLE.COM"] {
            let status = probe_listed_host(
                &gate,
                listed.clone(),
                variant,
                Some(22),
                &up,
                Duration::from_secs(5),
            )
            .await
            .unwrap_or_else(|error| panic!("{variant} not found: {error}"));
            assert_eq!(status.auth, HostAuth::Shell);
        }
    }

    /// Catches: a probe cancelled mid-flight (client disconnect) leaving the
    /// gate's only permit or the host slot held, so every later probe hangs.
    #[tokio::test]
    async fn a_cancelled_probe_leaves_the_gate_and_the_host_slot_usable() {
        let counter = counting_script("ssh-r6-cancel", 1);
        let gate = ProbeGate::new(1);
        let listed = vec![config_host("dropped")];
        let timeout = Duration::from_secs(5);
        let cancelled = tokio::time::timeout(
            Duration::from_millis(200),
            probe_listed_host(&gate, listed.clone(), "dropped", None, &counter, timeout),
        )
        .await;
        assert!(cancelled.is_err(), "the probe was meant to still run");
        let next = tokio::time::timeout(
            Duration::from_secs(4),
            probe_listed_host(&gate, listed, "dropped", None, &counter, timeout),
        )
        .await
        .expect("a cancelled probe left a permit or the host slot held")
        .unwrap();
        assert_eq!(next.auth, HostAuth::Shell);
    }

    /// Catches: the permit surviving a timed-out probe, so with every permit
    /// taken by hung hosts no other host is ever probed again.
    #[tokio::test]
    async fn a_timed_out_probe_releases_its_permit_to_the_next_host() {
        // `exec sleep`, so the slow fixture is one process with no grandchild
        // to outlive the kill. It never finishes inside the harness bound, so
        // only its timeout can hand the permit on.
        let script = crate::test_support::fake_ssh_script(
            "ssh-r6-timeout-permit",
            "case \"$*\" in *slow*) exec sleep 60;; esac; exit 0",
            &format!(
                "echo %* | {} slow >nul\r\nif not errorlevel 1 {} -n 61 127.0.0.1 >nul\r\nexit /b 0",
                crate::test_support::system32_exe("findstr.exe"),
                crate::test_support::system32_exe("ping.exe"),
            ),
        );
        let gate = ProbeGate::new(1);
        // Two budgets, never one: the slow host's timeout is the behaviour
        // under test; the fast host's only has to let a process start on a
        // loaded machine, so it is generous. The fast clock starts once it
        // holds the permit, not while it waits for one.
        let slow_timeout = Duration::from_secs(1);
        let fast_timeout = Duration::from_secs(30);
        // Strictly larger than the slow timeout plus exec.rs's kill grace and
        // reap bound (1s + 2s) plus the whole fast budget.
        let harness = Duration::from_secs(50);
        let (slow, fast) = (config_host("slow"), config_host("fast"));
        // `join!` polls in order, so the slow probe takes the only permit
        // before the fast one queues on it.
        let (slow_auth, fast_auth) = tokio::time::timeout(harness, async {
            tokio::join!(
                probe_host_gated(&gate, &slow, &script, slow_timeout),
                probe_host_gated(&gate, &fast, &script, fast_timeout),
            )
        })
        .await
        .expect("the permit of a timed-out probe was never released");
        assert_eq!(slow_auth, HostAuth::Unreachable);
        assert_eq!(fast_auth, HostAuth::Shell);
    }

    /// Catches: a timed-out probe relying on `kill_on_drop`, which ends only
    /// the direct ssh, so a `ProxyCommand`-shaped child keeps running.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_timed_out_probe_kills_the_grandchild_it_forked() {
        use crate::tunnels::exec::grandchild_fixture::{
            assert_process_gone, forking_ssh, grandchild_pid,
        };
        let (ssh, marker) = forking_ssh("ssh-r6-probe-timeout-forks");
        let auth = probe_host_gated(
            &ProbeGate::new(1),
            &config_host("forks"),
            &ssh,
            Duration::from_secs(2),
        )
        .await;
        assert_eq!(auth, HostAuth::Unreachable);
        let pid = grandchild_pid(&marker).await;
        assert_process_gone(pid).await;
    }

    /// Catches: a cancelled probe (the HTTP request torn down mid-probe)
    /// leaving the child the ssh forked running.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_cancelled_probe_kills_the_grandchild_it_forked() {
        use crate::tunnels::exec::grandchild_fixture::{
            assert_process_gone, forking_ssh, grandchild_pid,
        };
        let (ssh, marker) = forking_ssh("ssh-r6-probe-cancel-forks");
        let task = tokio::spawn(async move {
            probe_host_gated(
                &ProbeGate::new(1),
                &config_host("forks"),
                &ssh,
                Duration::from_secs(120),
            )
            .await
        });
        let pid = grandchild_pid(&marker).await;
        task.abort();
        let _ = task.await;
        assert_process_gone(pid).await;
    }

    /// Catches: single-flight applying only between a bulk and a single probe,
    /// so two overlapping bulk probes (two panels, a retry) spawn every host twice.
    #[tokio::test]
    async fn two_overlapping_bulk_probes_spawn_each_host_once() {
        let counter = counting_script("ssh-r6-two-bulks", 1);
        let gate = ProbeGate::new(2);
        let listed: Vec<DiscoveredHost> = (0..6).map(|i| config_host(&format!("b{i}"))).collect();
        let (cache_a, cache_b) = (tokio::sync::Mutex::new(None), tokio::sync::Mutex::new(None));
        let timeout = Duration::from_secs(10);
        let (a, b) = tokio::join!(
            probe_cached_with(&gate, &cache_a, listed.clone(), &counter, timeout),
            probe_cached_with(&gate, &cache_b, listed.clone(), &counter, timeout),
        );
        assert!(a.unwrap().iter().all(|s| s.auth == HostAuth::Shell));
        assert!(b.unwrap().iter().all(|s| s.auth == HostAuth::Shell));
        assert_eq!(spawns(&counter), 6);
    }
}

#[cfg(test)]
mod refresh_review_tests {
    use super::*;

    // Catches: desktop profile CRUD persisting changes without refreshing peer Settings.
    #[test]
    fn tunnel_owner_save_and_delete_wake_settings_readers() {
        let state = crate::state::tests_support::make_test_app_state();
        let mut events = state.event_bus.subscribe();
        let profile = TunnelProfile::new("fixture", "not-contacted.example", "fixture");
        save_profile(&state, profile.clone()).unwrap();
        let notice = events.try_recv().expect("tunnel save did not publish");
        assert!(
            matches!(notice, crate::state::AppEvent::SettingsChanged(ref change) if change.section == "tunnels" && change.persisted && change.applied)
        );
        assert!(delete_profile(&state, &profile.id).unwrap());
        let notice = events.try_recv().expect("tunnel delete did not publish");
        assert!(
            matches!(notice, crate::state::AppEvent::SettingsChanged(ref change) if change.section == "tunnels" && change.persisted && change.applied)
        );
        assert!(
            ProfileStore::load_all(&state.data_dir, None)
                .unwrap()
                .is_empty()
        );
    }
    // Catches: failed validation or deleting a missing profile announcing a durable change.
    #[test]
    fn failed_tunnel_writes_do_not_wake_settings_readers() {
        let state = crate::state::tests_support::make_test_app_state();
        let mut events = state.event_bus.subscribe();
        let mut profile = TunnelProfile::new("fixture", "not-contacted.example", "fixture");
        profile.ssh.port = 0;
        assert!(save_profile(&state, profile).is_err());
        assert!(!delete_profile(&state, "missing").unwrap());
        assert!(events.try_recv().is_err());
    }

    // Catches: HTTP save/delete losing or duplicating the shared desktop publication path.
    #[tokio::test]
    async fn http_tunnel_crud_publishes_once_per_persisted_change() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut events = state.event_bus.subscribe();
        let profile = TunnelProfile::new("fixture", "not-contacted.example", "fixture");
        let response = save_tunnel_profile(
            State(state.clone()),
            Json(serde_json::to_value(&profile).unwrap()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let event = events.try_recv().expect("HTTP save must publish");
        assert!(
            matches!(event, crate::state::AppEvent::SettingsChanged(ref change) if change.section == "tunnels" && change.persisted)
        );
        assert!(events.try_recv().is_err());
        let response = delete_tunnel_profile(State(state), Path(profile.id)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let event = events.try_recv().expect("HTTP delete must publish");
        assert!(
            matches!(event, crate::state::AppEvent::SettingsChanged(ref change) if change.section == "tunnels" && change.persisted)
        );
        assert!(events.try_recv().is_err());
    }
}

#[cfg(test)]
mod tunnel_status_shape_tests {
    use super::*;

    async fn json_of(response: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// Catches (review #72): the HTTP status handlers serializing the raw
    /// `TunnelStatus` enum while IPC answers `{type: ...}`, so the browser UI's
    /// `startTunnel` poll never sees `status.type` and polls forever.
    #[tokio::test]
    async fn http_tunnel_status_has_the_same_type_shape_as_ipc() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let id = state
            .tunnel_manager
            .start_with_binary_for_test(
                TunnelProfile::new("shape", "example.invalid", "boss"),
                PathBuf::from("/nonexistent/ssh"),
            )
            .await
            .unwrap();

        let single = json_of(get_tunnel_status(State(state.clone()), Path(id.clone())).await).await;
        assert!(single["status"]["type"].is_string(), "single: {single}");
        let list = json_of(list_active_tunnels(State(state.clone())).await).await;
        assert!(list[0]["status"]["type"].is_string(), "list: {list}");
        state.tunnel_manager.shutdown_all_and_wait().await;
    }

    /// Catches (review #140): the HTTP save route requiring an id (422 in browser
    /// mode) where IPC generates one for a new profile.
    #[tokio::test]
    async fn http_save_generates_an_id_for_a_new_profile() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut body = serde_json::json!(TunnelProfile::new("n", "example.com", "u"));
        body.as_object_mut().unwrap().remove("id");
        let response = save_tunnel_profile(State(state.clone()), Json(body)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let saved = json_of(response).await;
        assert!(
            saved["id"].as_str().is_some_and(|id| !id.is_empty()),
            "{saved}"
        );
    }

    /// Catches (review #140): HTTP audit rows keeping the raw stored shape while
    /// IPC answers `{tunnel_id, timestamp, kind, message}`.
    #[tokio::test]
    async fn http_audit_rows_have_the_ipc_shape() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        state
            .tunnel_audit
            .lock()
            .insert(
                "t1",
                super::super::audit::EventKind::Error,
                serde_json::json!({"message":"boom"}),
            )
            .unwrap();
        let response = get_tunnel_audit(
            State(state.clone()),
            Path("t1".to_string()),
            Query(AuditQuery { limit: None }),
        )
        .await;
        let rows = json_of(response).await;
        assert_eq!(rows[0]["message"], "boom", "{rows}");
        assert!(rows[0]["timestamp"].is_string(), "{rows}");
    }
}

// ── Tests ───────────────────────────────────────────────────
//
// Route-level HTTP tests using the `build_router(...).oneshot(request)`
// pattern established in `mcp_http/mod.rs` / `mcp_http/config_routes.rs`.
// None of these handlers call `require_local_or_auth` (unlike most of
// `config_routes.rs`), so requests don't need a `ConnectInfo` extension.
#[cfg(test)]
mod http_route_tests {
    use super::*;
    use crate::state::tests_support::make_test_app_state;
    use crate::tunnels::audit::EventKind;
    use crate::tunnels::profile::TunnelProfile;
    use crate::tunnels::storage::ProfileStore;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn test_state() -> Arc<AppState> {
        Arc::new(make_test_app_state())
    }

    fn app(state: Arc<AppState>) -> axum::Router {
        crate::mcp_http::build_router(state, false, true)
    }

    async fn body_json(resp: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("read body");
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body was not JSON: {e}, raw: {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    }

    fn get(path: &str) -> Request<Body> {
        Request::get(path).body(Body::empty()).unwrap()
    }

    fn post_json(path: &str, body: &serde_json::Value) -> Request<Body> {
        Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    fn delete(path: &str) -> Request<Body> {
        Request::delete(path).body(Body::empty()).unwrap()
    }

    fn valid_profile_json() -> serde_json::Value {
        serde_json::to_value(TunnelProfile::new("my-tunnel", "example.com", "alice")).unwrap()
    }

    // ── list/save/delete profiles ───────────────────────────

    #[tokio::test]
    async fn list_tunnel_profiles_returns_empty_when_none_saved() {
        let resp = app(test_state())
            .oneshot(get("/tunnels/profiles"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        assert_eq!(json, serde_json::json!([]));
    }

    #[tokio::test]
    async fn list_tunnel_profiles_returns_profiles_saved_directly_to_disk() {
        let state = test_state();
        let profile = TunnelProfile::new("staging", "host.example.com", "alice");
        ProfileStore::save(&state.data_dir, &profile).unwrap();

        let resp = app(state).oneshot(get("/tunnels/profiles")).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        let arr = json.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["name"], "staging");
    }

    #[tokio::test]
    async fn save_tunnel_profile_persists_a_valid_profile() {
        let state = test_state();
        let profile = valid_profile_json();
        let expected_id = profile["id"].as_str().unwrap().to_string();

        let resp = app(state.clone())
            .oneshot(post_json("/tunnels/profiles", &profile))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        assert_eq!(json["id"], expected_id);

        let saved = ProfileStore::load_all(&state.data_dir, None).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, expected_id);
    }

    #[tokio::test]
    async fn save_tunnel_profile_rejects_invalid_profile_with_400() {
        let mut profile = valid_profile_json();
        profile["ssh"]["host"] = serde_json::Value::String(String::new());

        let resp = app(test_state())
            .oneshot(post_json("/tunnels/profiles", &profile))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let json = body_json(resp).await;
        assert!(
            json["error"].as_str().unwrap().contains("host"),
            "expected a host-related error, got: {json}"
        );
    }

    // --- IPC/HTTP parity bug, NOW FIXED (see plan Phase 1): `save_tunnel_profile` ---
    //
    // Both the HTTP route and the Tauri command (`tauri_commands::save_tunnel_profile`)
    // now call the shared `save_tunnel_profile_impl`, which mints a fresh UUID
    // for an empty/missing `id` before validating — previously only the Tauri
    // command did this (verified pre-fix: the HTTP route deserialized
    // `Json<TunnelProfile>` directly with no such step, so an empty `id`
    // reached `validate()` unchanged and was rejected as "not a valid UUID").
    #[tokio::test]
    async fn http_save_generates_an_id_for_an_empty_id_matching_ipc() {
        let mut profile = valid_profile_json();
        profile["id"] = serde_json::Value::String(String::new());

        let resp = app(test_state())
            .oneshot(post_json("/tunnels/profiles", &profile))
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        let generated_id = json["id"].as_str().expect("id must be a string");
        assert!(
            uuid::Uuid::parse_str(generated_id).is_ok(),
            "expected a generated UUID, got: {generated_id}"
        );
    }

    // The IPC-side counterpart (`tauri_commands::save_tunnel_profile`) now
    // calls the exact same `save_tunnel_profile_impl` this HTTP test exercises
    // above — previously that logic could only be verified by reading source,
    // since `tauri::State<'_, Arc<AppState>>` has no public constructor
    // outside a running Tauri app (see `pty.rs`'s
    // `get_session_foreground_process_impl` doc comment, the established
    // pattern this fix follows). Exercising `save_tunnel_profile_impl`
    // directly proves both transports now share one code path, not just one
    // behavior.
    #[test]
    fn save_tunnel_profile_impl_generates_an_id_for_an_empty_id() {
        let state = test_state();
        let mut profile = valid_profile_json();
        profile["id"] = serde_json::Value::String(String::new());

        let id = save_tunnel_profile_impl(&state, profile).unwrap();
        assert!(uuid::Uuid::parse_str(&id).is_ok(), "expected a UUID: {id}");

        let saved = ProfileStore::load_all(&state.data_dir, None).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, id);
    }

    #[test]
    fn save_tunnel_profile_impl_rejects_invalid_profile() {
        let state = test_state();
        let mut profile = valid_profile_json();
        profile["ssh"]["host"] = serde_json::Value::String(String::new());

        let err = save_tunnel_profile_impl(&state, profile).unwrap_err();
        assert!(matches!(err, SaveTunnelProfileError::Validation(_)));
    }

    #[tokio::test]
    async fn delete_tunnel_profile_returns_ok_true_when_deleted() {
        let state = test_state();
        let profile = TunnelProfile::new("to-delete", "host.example.com", "alice");
        ProfileStore::save(&state.data_dir, &profile).unwrap();

        let resp = app(state.clone())
            .oneshot(delete(&format!("/tunnels/profiles/{}", profile.id)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        assert_eq!(json["deleted"], true);

        let remaining = ProfileStore::load_all(&state.data_dir, None).unwrap();
        assert!(remaining.is_empty());
    }

    // --- IPC/HTTP parity bug, NOW FIXED (see plan Phase 1): `delete_tunnel_profile` ---
    //
    // Both transports now share `delete_tunnel_profile_impl`, which treats a
    // missing profile as an error (`DeleteTunnelProfileError::NotFound`,
    // mapped to HTTP 404 / IPC `Err("profile not found")`) — previously the
    // Tauri command returned `Ok(false)` silently for this case (verified
    // pre-fix by reading its source: `ProfileStore::delete(...).map_err(...)`
    // passed the bool straight through with no not-found handling) while HTTP
    // already answered 404. HTTP's existing, more REST-idiomatic behavior is
    // the one both sides now agree on.
    #[tokio::test]
    async fn http_delete_returns_404_for_a_missing_profile() {
        let resp = app(test_state())
            .oneshot(delete("/tunnels/profiles/does-not-exist"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    // The IPC-side counterpart (`tauri_commands::delete_tunnel_profile`) now
    // calls the exact same `delete_tunnel_profile_impl` this HTTP test
    // exercises above — see the comment above
    // `save_tunnel_profile_impl_generates_an_id_for_an_empty_id` for why this
    // is now directly testable instead of only readable-by-source.
    #[test]
    fn delete_tunnel_profile_impl_errors_for_a_missing_profile() {
        let state = test_state();
        let err = delete_tunnel_profile_impl(&state, "does-not-exist").unwrap_err();
        assert!(matches!(err, DeleteTunnelProfileError::NotFound));
    }

    #[test]
    fn delete_tunnel_profile_impl_succeeds_for_an_existing_profile() {
        let state = test_state();
        let profile = TunnelProfile::new("to-delete", "host.example.com", "alice");
        ProfileStore::save(&state.data_dir, &profile).unwrap();

        assert!(delete_tunnel_profile_impl(&state, &profile.id).is_ok());
        assert!(
            ProfileStore::load_all(&state.data_dir, None)
                .unwrap()
                .is_empty()
        );
    }

    // ── tunnel lifecycle ────────────────────────────────────

    #[tokio::test]
    async fn start_tunnel_returns_404_for_a_missing_profile() {
        let resp = app(test_state())
            .oneshot(
                Request::post("/tunnels/start/does-not-exist")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn stop_tunnel_returns_404_for_an_unknown_tunnel() {
        let resp = app(test_state())
            .oneshot(
                Request::post("/tunnels/stop/does-not-exist")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    // ── status queries ──────────────────────────────────────

    #[tokio::test]
    async fn list_active_tunnels_returns_empty_list_when_none_running() {
        let resp = app(test_state())
            .oneshot(get("/tunnels/active"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_json(resp).await, serde_json::json!([]));
    }

    #[tokio::test]
    async fn get_tunnel_status_returns_404_for_an_unknown_tunnel() {
        let resp = app(test_state())
            .oneshot(get("/tunnels/status/does-not-exist"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    // ── audit log ───────────────────────────────────────────

    #[tokio::test]
    async fn get_tunnel_audit_returns_empty_list_for_an_unknown_tunnel() {
        let resp = app(test_state())
            .oneshot(get("/tunnels/audit/never-existed"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_json(resp).await, serde_json::json!([]));
    }

    #[tokio::test]
    async fn get_tunnel_audit_default_limit_is_20() {
        let state = test_state();
        for i in 0..25_i64 {
            state
                .tunnel_audit
                .lock()
                .insert("t1", EventKind::Retry, serde_json::json!({"seq": i}))
                .unwrap();
        }

        let resp = app(state).oneshot(get("/tunnels/audit/t1")).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        let arr = json.as_array().unwrap();
        assert_eq!(arr.len(), 20, "default limit must be 20, got {}", arr.len());
    }

    #[tokio::test]
    async fn get_tunnel_audit_respects_the_limit_query_param() {
        let state = test_state();
        for i in 0..5_i64 {
            state
                .tunnel_audit
                .lock()
                .insert("t2", EventKind::Retry, serde_json::json!({"seq": i}))
                .unwrap();
        }

        let resp = app(state)
            .oneshot(get("/tunnels/audit/t2?limit=2"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let json = body_json(resp).await;
        let arr = json.as_array().unwrap();
        assert_eq!(arr.len(), 2);
    }

    // ── SSH config hosts / agent keys ───────────────────────

    /// Only that the route is registered and runs this handler. What it
    /// returns depends on the real `~/.ssh/config` (absent, present, or
    /// sandbox-denied), so the body is pinned through
    /// `list_ssh_config_hosts_from` below instead.
    #[tokio::test]
    async fn list_ssh_config_hosts_route_runs_its_handler() {
        let resp = app(test_state())
            .oneshot(get("/tunnels/ssh-hosts"))
            .await
            .unwrap();
        let status = resp.status();
        let json = body_json(resp).await;
        match status {
            StatusCode::OK => assert!(json.is_array(), "expected a JSON array, got: {json}"),
            StatusCode::INTERNAL_SERVER_ERROR => assert!(
                json["error"]
                    .as_str()
                    .is_some_and(|error| error.contains("SSH config")),
                "expected an SSH config error, got: {json}"
            ),
            other => panic!("GET /tunnels/ssh-hosts answered {other}: {json}"),
        }
    }

    fn ssh_config_fixture(contents: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config");
        std::fs::write(&path, contents).unwrap();
        (dir, path)
    }

    #[tokio::test]
    async fn list_ssh_config_hosts_lists_only_concrete_aliases() {
        let (_dir, path) = ssh_config_fixture(
            b"Host zeta alpha\n  HostName example.test\nHost alpha\n  User boss\n\
              Host * !internal\n  ServerAliveInterval 10\nHost web-? db*\n  Port 2222\n\
              Host gamma !beta\n  User ops\n",
        );
        let resp = list_ssh_config_hosts_from(Some(&path));
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            body_json(resp).await,
            serde_json::json!(["alpha", "gamma", "zeta"])
        );
    }

    #[tokio::test]
    async fn list_ssh_config_hosts_answers_an_empty_list_for_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let resp = list_ssh_config_hosts_from(Some(&dir.path().join("absent")));
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_json(resp).await, serde_json::json!([]));
        let resp = list_ssh_config_hosts_from(None);
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(body_json(resp).await, serde_json::json!([]));
    }

    #[tokio::test]
    async fn list_ssh_config_hosts_answers_500_for_an_unparseable_file() {
        let (_dir, path) = ssh_config_fixture(b"Host alpha\n  Port notaport\n");
        let resp = list_ssh_config_hosts_from(Some(&path));
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let json = body_json(resp).await;
        assert!(
            json["error"]
                .as_str()
                .is_some_and(|error| error.starts_with("failed to parse SSH config")),
            "{json}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn list_ssh_config_hosts_answers_500_for_an_unreadable_file() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, path) = ssh_config_fixture(b"Host alpha\n");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&path).is_ok() {
            // Root ignores the mode bits; there is no unreadable file to test.
            return;
        }
        let resp = list_ssh_config_hosts_from(Some(&path));
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let json = body_json(resp).await;
        assert!(
            json["error"]
                .as_str()
                .is_some_and(|error| error.starts_with("failed to read SSH config")),
            "{json}"
        );
    }

    /// L1: the IPC command (`tauri_commands::list_ssh_config_hosts`, which
    /// returns `load_ssh_config_hosts`) and the HTTP route agree on every
    /// outcome: hosts, an empty list for a missing file, and an error — not
    /// an IPC `[]` — for a file that cannot be read or parsed. The error never
    /// names the config's path (it would leak the home directory to a remote
    /// client).
    #[tokio::test]
    async fn ssh_config_hosts_ipc_and_http_agree_and_errors_name_no_path() {
        let (_ok_dir, ok) = ssh_config_fixture(b"Host alpha\n  User boss\n");
        let (bad_dir, bad) = ssh_config_fixture(b"Host alpha\n  Port notaport\n");
        let missing = bad_dir.path().join("absent");
        let mut cases = vec![(ok, true), (missing, true), (bad.clone(), false)];
        #[cfg(unix)]
        let (_unreadable_dir, unreadable) = ssh_config_fixture(b"Host alpha\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).unwrap();
            if std::fs::File::open(&unreadable).is_err() {
                cases.push((unreadable.clone(), false));
            }
        }
        for (path, succeeds) in cases {
            let ipc = load_ssh_config_hosts_from(Some(&path));
            let http = list_ssh_config_hosts_from(Some(&path));
            let status = http.status();
            let body = body_json(http).await;
            match ipc {
                Ok(hosts) => {
                    assert!(succeeds, "{}: IPC answered {hosts:?}", path.display());
                    assert_eq!(status, StatusCode::OK, "{}", path.display());
                    assert_eq!(body, serde_json::json!(hosts));
                }
                Err(error) => {
                    assert!(!succeeds, "{}: IPC failed: {error}", path.display());
                    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
                    assert_eq!(body["error"], error, "both transports carry one message");
                    let dir = path.parent().unwrap().to_string_lossy().into_owned();
                    assert!(!error.contains(&dir), "error names the path: {error}");
                    assert!(
                        !error.contains("config\""),
                        "error quotes a file name: {error}"
                    );
                }
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o644));
        }
    }

    #[tokio::test]
    async fn list_agent_keys_runs_its_handler_and_returns_json() {
        // Environment-dependent (shells out to the real `ssh-add -l`), so this
        // only pins that the route runs the real handler rather than a stub:
        // either a 200 with main's IPC-shaped `{keys: [...], agent_type}` object,
        // or a 500 whose error mentions ssh-add.
        let resp = app(test_state())
            .oneshot(get("/tunnels/agent-keys"))
            .await
            .unwrap();
        let status = resp.status();
        let json = body_json(resp).await;
        if status == StatusCode::OK {
            assert!(
                json["keys"].is_array() && json["agent_type"].is_string(),
                "expected the SshAgentInfo shape, got: {json}"
            );
        } else {
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert!(
                json["error"].as_str().unwrap_or("").contains("ssh-add"),
                "expected an ssh-add-related error, got: {json}"
            );
        }
    }
}

// ── Helper tests (moved from tauri_commands.rs: main moved these helpers here) ──
//
// The tunnel `#[tauri::command]` fns in tauri_commands.rs take `tauri::State<'_, Arc<AppState>>`
// directly with no plain-`&AppState` `_impl` twin to call instead (unlike
// e.g. `pty.rs`'s `get_session_foreground_process`/`list_active_sessions`).
// `tauri::State<'r, T>` wraps a private `&'r T` with no public constructor
// outside a running Tauri app (confirmed by reading `tauri::state::State`'s
// definition — a tuple struct with a private field, only ever built by
// `StateManager::get`), and no test anywhere in this codebase constructs one
// (see `pty.rs`'s doc comment on `list_active_sessions_impl`, which
// documents this exact gap for a different command). Extracting a testable
// `_impl` twin is a production-code change, out of scope for this test-only
// pass — so these tests cover the free functions that ARE directly callable
// (`status_to_frontend`, `extract_audit_message`, `detect_agent_type`), which
// is as close to full command coverage as this pass can safely get. The
// three IPC-side halves of the known parity bugs (see plan Phase 1) are
// documented in `commands.rs`'s test module instead, next to their HTTP-side
// pinning tests, citing the exact source lines that diverge.
#[cfg(test)]
mod helper_tests {
    use super::*;
    use crate::tunnels::supervisor::TunnelStatus;

    // ── status_to_frontend ──────────────────────────────────

    #[test]
    fn status_to_frontend_starting() {
        assert_eq!(
            status_to_frontend(&TunnelStatus::Starting),
            serde_json::json!({"type": "starting"})
        );
    }

    #[test]
    fn status_to_frontend_connected() {
        assert_eq!(
            status_to_frontend(&TunnelStatus::Connected),
            serde_json::json!({"type": "connected"})
        );
    }

    #[test]
    fn status_to_frontend_reconnecting_carries_attempt_and_reason() {
        let status = TunnelStatus::Reconnecting {
            attempt: 3,
            reason: "ConnectionRefused".to_string(),
        };
        assert_eq!(
            status_to_frontend(&status),
            serde_json::json!({"type": "reconnecting", "attempt": 3, "reason": "ConnectionRefused"})
        );
    }

    #[test]
    fn status_to_frontend_stopped_carries_reason() {
        let status = TunnelStatus::Stopped {
            reason: "max retries exceeded".to_string(),
        };
        assert_eq!(
            status_to_frontend(&status),
            serde_json::json!({"type": "stopped", "reason": "max retries exceeded"})
        );
    }

    #[test]
    fn status_to_frontend_error_carries_message() {
        let status = TunnelStatus::Error {
            message: "boom".to_string(),
        };
        assert_eq!(
            status_to_frontend(&status),
            serde_json::json!({"type": "error", "message": "boom"})
        );
    }

    // ── extract_audit_message ───────────────────────────────

    #[test]
    fn extract_audit_message_prefers_a_structured_message_field() {
        let detail = serde_json::json!({"message": "explicit message"});
        assert_eq!(
            extract_audit_message(&detail),
            Some("explicit message".to_string())
        );
    }

    #[test]
    fn extract_audit_message_falls_back_to_a_structured_reason_field() {
        let detail = serde_json::json!({"reason": "explicit reason"});
        assert_eq!(
            extract_audit_message(&detail),
            Some("explicit reason".to_string())
        );
    }

    #[test]
    fn extract_audit_message_message_field_wins_over_reason_field() {
        let detail = serde_json::json!({"message": "m", "reason": "r"});
        assert_eq!(extract_audit_message(&detail), Some("m".to_string()));
    }

    #[test]
    fn extract_audit_message_parses_message_out_of_a_debug_repr_status() {
        // The status callback stores the Debug repr of an Error/Stopped status
        // under a "status" key, e.g. {"status": "Error { message: \"...\" }"}.
        let detail = serde_json::json!({
            "status": "Error { message: \"connection refused\" }"
        });
        assert_eq!(
            extract_audit_message(&detail),
            Some("connection refused".to_string())
        );
    }

    #[test]
    fn extract_audit_message_parses_reason_out_of_a_debug_repr_status() {
        let detail = serde_json::json!({
            "status": "Stopped { reason: \"AuthFailed\" }"
        });
        assert_eq!(
            extract_audit_message(&detail),
            Some("AuthFailed".to_string())
        );
    }

    #[test]
    fn extract_audit_message_falls_back_to_the_raw_status_string() {
        // A status Debug repr with neither "message: " nor "reason: " inside
        // it (e.g. a unit variant) is returned as-is.
        let detail = serde_json::json!({"status": "Connected"});
        assert_eq!(
            extract_audit_message(&detail),
            Some("Connected".to_string())
        );
    }

    #[test]
    fn extract_audit_message_stringifies_an_unrecognized_nonempty_detail() {
        let detail = serde_json::json!({"other": 1});
        assert_eq!(extract_audit_message(&detail), Some(detail.to_string()));
    }

    #[test]
    fn extract_audit_message_returns_none_for_null() {
        assert_eq!(extract_audit_message(&serde_json::Value::Null), None);
    }

    #[test]
    fn extract_audit_message_returns_none_for_an_empty_object() {
        assert_eq!(extract_audit_message(&serde_json::json!({})), None);
    }

    // ── detect_agent_type ───────────────────────────────────
    //
    // `SSH_AUTH_SOCK` is process-global env state — serialize with the same
    // `#[serial_test::serial]` + `unsafe { std::env::set_var }`/restore
    // pattern already used for `resolve_github_token`/
    // `finding_confidence_threshold` in this codebase. Any sock value that
    // doesn't match one of the `contains(...)` branches (including empty)
    // falls through to an unconditional, un-mockable filesystem check for a
    // real 1Password socket file — confirmed present on this machine, which
    // is why the fallback test below accepts either of its two valid
    // outputs rather than asserting one specific string.
    #[test]
    #[serial_test::serial]
    fn detect_agent_type_recognizes_1password_socket_path() {
        let _guard = EnvVarGuard::set("SSH_AUTH_SOCK", "/tmp/com.1password.agent.sock");
        assert_eq!(detect_agent_type(), "1Password");
    }

    #[test]
    #[serial_test::serial]
    fn detect_agent_type_recognizes_1password_legacy_socket_marker() {
        let _guard = EnvVarGuard::set("SSH_AUTH_SOCK", "/tmp/2BUA8C4S2C.ssh.sock");
        assert_eq!(detect_agent_type(), "1Password");
    }

    #[test]
    #[serial_test::serial]
    fn detect_agent_type_recognizes_secretive_socket_path() {
        let _guard = EnvVarGuard::set("SSH_AUTH_SOCK", "/tmp/secretive.sock");
        assert_eq!(detect_agent_type(), "Secretive");
    }

    #[test]
    #[serial_test::serial]
    fn detect_agent_type_recognizes_gpg_agent_socket_path() {
        let _guard = EnvVarGuard::set("SSH_AUTH_SOCK", "/tmp/gpg-agent.ssh");
        assert_eq!(detect_agent_type(), "GPG Agent");
    }

    #[test]
    #[serial_test::serial]
    fn detect_agent_type_recognizes_gnupg_socket_path() {
        let _guard = EnvVarGuard::set("SSH_AUTH_SOCK", "/tmp/gnupg/S.gpg-agent.ssh");
        assert_eq!(detect_agent_type(), "GPG Agent");
    }

    #[test]
    #[serial_test::serial]
    fn detect_agent_type_falls_back_to_generic_ssh_agent_for_an_unrecognized_socket() {
        // A sock value that doesn't match any of the content checks still
        // passes through the unconditional "is the real 1Password socket
        // file present on disk" check below them before reaching the final
        // is_empty()/non-empty fallback — on a machine where 1Password is
        // actually installed (confirmed: this one), that check wins and
        // returns "SSH Agent (1Password available)" instead of "SSH Agent".
        // Both are the function's real, intended outputs for this branch;
        // only the on-disk fixture (which this test cannot control without
        // changing production code) decides which one a given run observes.
        let _guard = EnvVarGuard::set("SSH_AUTH_SOCK", "/tmp/some-other-agent.sock");
        let result = detect_agent_type();
        assert!(
            result == "SSH Agent" || result == "SSH Agent (1Password available)",
            "unexpected agent type: {result}"
        );
    }

    /// RAII guard that sets an env var and restores its previous value (or
    /// removes it if it was unset) on drop — mirrors the manual
    /// set/restore-at-end-of-test pattern used elsewhere in this codebase,
    /// but panic-safe (an assertion failure mid-test still restores).
    struct EnvVarGuard {
        key: &'static str,
        previous: Option<String>,
    }

    impl EnvVarGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let previous = std::env::var(key).ok();
            // SAFETY: serialized by `#[serial_test::serial]` on every test
            // that touches this env var, so no other thread reads/writes it
            // concurrently.
            unsafe { std::env::set_var(key, value) };
            Self { key, previous }
        }
    }

    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            // SAFETY: see `set` above.
            unsafe {
                match &self.previous {
                    Some(v) => std::env::set_var(self.key, v),
                    None => std::env::remove_var(self.key),
                }
            }
        }
    }
}
