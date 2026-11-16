use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::agent::discover_agent_socket;
use super::classifier::{ExitReason, classify_exit};
use super::command::{
    build_ssh_base_args, build_ssh_daemon_probe_args, build_ssh_env, build_ssh_test_args,
    ensure_ssh_control_dir,
};
use super::profile::TunnelProfile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExecOutput {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) code: Option<i32>,
}

pub(crate) async fn ssh_exec(
    profile: &TunnelProfile,
    remote_command: &str,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> Result<ExecOutput, ExitReason> {
    ssh_exec_with_binary(profile, remote_command, stdin, timeout, Path::new("ssh")).await
}

pub(crate) async fn ssh_exec_with_binary(
    profile: &TunnelProfile,
    remote_command: &str,
    stdin: Option<&[u8]>,
    timeout: Duration,
    ssh_binary: &Path,
) -> Result<ExecOutput, ExitReason> {
    let mut args = build_ssh_base_args(profile);
    args.push("-T".to_string());
    args.push("--".to_string());
    args.push(format!("{}@{}", profile.ssh.user, profile.ssh.host));
    args.push(remote_command.to_string());

    run_process(ssh_binary, &args, stdin, timeout).await
}

/// Test Connection's one-shot SSH check (`command::build_ssh_test_args`):
/// connect, authenticate, run `true`, exit — through the same runner, agent
/// socket and exit classification as every other one-shot ssh here.
pub(crate) async fn ssh_check(
    ssh: &crate::ssh_connection::SshConnectionParams,
    timeout: Duration,
) -> Result<(), ExitReason> {
    ssh_check_with_binary(ssh, timeout, Path::new("ssh")).await
}

pub(crate) async fn ssh_check_with_binary(
    ssh: &crate::ssh_connection::SshConnectionParams,
    timeout: Duration,
    ssh_binary: &Path,
) -> Result<(), ExitReason> {
    run_process(ssh_binary, &build_ssh_test_args(ssh), None, timeout)
        .await
        .map(|_| ())
}

/// Test Connection's daemon check over SSH: stdio-forward to the daemon's port
/// on the remote host's loopback (`command::build_ssh_daemon_probe_args`) and
/// send `request` through it, returning whatever the daemon answered.
///
/// stdin is held open until ssh exits instead of being closed after the
/// request: closing it half-closes the forwarded TCP connection, which an HTTP
/// server may treat as a client that went away before its response. ssh's
/// stdio forwarding ends the channel by itself once the daemon closes its end.
pub(crate) async fn ssh_daemon_request_with_binary(
    ssh: &crate::ssh_connection::SshConnectionParams,
    remote_port: u16,
    request: &[u8],
    timeout: Duration,
    ssh_binary: &Path,
) -> Result<ExecOutput, ExitReason> {
    run_process_with(
        ssh_binary,
        &build_ssh_daemon_probe_args(ssh, remote_port),
        Some(request),
        StdinEnd::HoldOpen,
        timeout,
    )
    .await
}

pub(crate) async fn scp_push(
    profile: &TunnelProfile,
    local: &Path,
    remote: &str,
    timeout: Duration,
) -> Result<(), ExitReason> {
    scp_push_with_binaries(
        profile,
        local,
        remote,
        timeout,
        Path::new("scp"),
        Path::new("ssh"),
    )
    .await
}

/// `user@host:path` for scp. scp splits the host from the path at the first
/// `:`, so an IPv6 host (the only host `SshConnectionParams::validate` lets
/// contain `:`) is bracketed: `user@[::1]:path`. ssh itself takes the bare
/// address, so only scp's destination brackets it.
fn scp_destination(user: &str, host: &str, path: &str) -> String {
    if crate::ssh_connection::is_ipv6_literal(host) {
        format!("{user}@[{host}]:{path}")
    } else {
        format!("{user}@{host}:{path}")
    }
}

pub(crate) async fn scp_push_with_binaries(
    profile: &TunnelProfile,
    local: &Path,
    remote: &str,
    timeout: Duration,
    scp_binary: &Path,
    ssh_binary: &Path,
) -> Result<(), ExitReason> {
    validate_remote_path(remote)?;
    let staged = format!("{remote}.tmp-{}", uuid::Uuid::new_v4());
    let mut args = build_ssh_base_args(profile);
    args.push("--".to_string());
    args.push(local.to_string_lossy().into_owned());
    args.push(scp_destination(
        &profile.ssh.user,
        &profile.ssh.host,
        &staged,
    ));

    run_process(scp_binary, &args, None, timeout).await?;

    let command = format!(
        "mv -f {} {} && chmod 755 {}",
        shell_path(&staged),
        shell_path(remote),
        shell_path(remote)
    );
    ssh_exec_with_binary(profile, &command, None, timeout, ssh_binary).await?;
    Ok(())
}

/// How long a timed-out one-shot's process group gets after SIGTERM before it
/// is SIGKILLed, and how long the reap of the direct child may take after
/// that. Both bound a cleanup step, never the behaviour under test.
const KILL_GRACE: Duration = Duration::from_secs(1);
const REAP_BOUND: Duration = Duration::from_secs(2);

/// Signals a one-shot's whole process group (Windows: its process tree) when
/// dropped while still armed — the cancellation path, where `run_process`'s
/// future is dropped mid-wait (an HTTP request torn down, an outer
/// `tokio::time::timeout`). `kill_on_drop` alone ends only the direct child,
/// so a `sh`/`ssh` that forked (a `ProxyCommand`, a backgrounded job) would
/// leave that grandchild running: the `sleep 3600` leak class in
/// src-tauri/AGENTS.md "Killing a Child Process".
struct ProcessGroupGuard(Option<u32>);

impl ProcessGroupGuard {
    /// The direct child has been reaped; only a straggler could remain, and
    /// the normal-exit path does not own those.
    fn disarm(&mut self) {
        self.0 = None;
    }

    fn kill_now(&mut self) {
        if let Some(pid) = self.0.take() {
            #[cfg(unix)]
            tuic_core::process_tree::kill_process_group(pid);
            #[cfg(windows)]
            tuic_core::process_tree::kill_process_tree(pid);
        }
    }
}

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
}

/// End a timed-out one-shot and everything it started, then confirm the reap
/// of the direct child — every wait bounded. Unix: SIGTERM the group, a short
/// grace, SIGKILL the group. Windows: `taskkill /T /F`.
async fn kill_one_shot(child: &mut tokio::process::Child, guard: &mut ProcessGroupGuard) {
    #[cfg(unix)]
    if let Some(pid) = guard.0 {
        tuic_core::process_tree::terminate_process_group(pid);
        if tokio::time::timeout(KILL_GRACE, child.wait())
            .await
            .is_err()
        {
            tracing::debug!(
                source = "tunnel_exec",
                pid,
                "one-shot ignored SIGTERM; killing its process group"
            );
        }
    }
    // SIGKILL whatever is left of the group even when the leader exited on
    // SIGTERM: a member that ignores SIGTERM would otherwise survive it.
    guard.kill_now();
    let _ = child.start_kill();
    if tokio::time::timeout(REAP_BOUND, child.wait())
        .await
        .is_err()
    {
        tracing::warn!(
            source = "tunnel_exec",
            "timed-out one-shot was not reaped within the bound"
        );
    }
}

/// What happens to a one-shot's stdin once its payload is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StdinEnd {
    /// Closed, so the child reads EOF (every remote command here).
    Close,
    /// Kept open until the child exits (stdio forwarding; see
    /// [`ssh_daemon_request_with_binary`]).
    HoldOpen,
}

async fn run_process(
    binary: &Path,
    args: &[String],
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> Result<ExecOutput, ExitReason> {
    run_process_with(binary, args, stdin, StdinEnd::Close, timeout).await
}

async fn run_process_with(
    binary: &Path,
    args: &[String],
    stdin: Option<&[u8]>,
    stdin_end: StdinEnd,
    timeout: Duration,
) -> Result<ExecOutput, ExitReason> {
    ensure_ssh_control_dir().map_err(|error| {
        ExitReason::Unknown(format!("failed to create SSH control directory: {error}"))
    })?;
    let agent_socket = discover_agent_socket();
    let env = build_ssh_env(agent_socket.as_deref());

    let mut command = tuic_ipc::process::background_tokio_command(binary);
    command.args(args).envs(
        env.iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    );

    let output = run_command_with(command, stdin, stdin_end, timeout).await?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let code = output.status.code();
    if !output.status.success() {
        return Err(classify_exit(&stderr, code));
    }

    Ok(ExecOutput {
        stdout,
        stderr,
        code,
    })
}

/// A bounded one-shot's raw result, before any exit classification.
pub(crate) struct RawOutput {
    pub(crate) status: std::process::ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

/// Run an already-built `command` (program, args, env) with no stdin, under
/// the same process-group spawn, bounded group kill on timeout, bounded reap
/// and drop guard as every one-shot ssh/scp here. The exit status is returned
/// unclassified; only a timeout ([`ExitReason::Timeout`]) or a spawn/wait
/// failure ([`ExitReason::Unknown`]) is an error. Used by the SSH host probe
/// (`tunnels::commands::run_probe`), which classifies its own exits.
pub(crate) async fn run_bounded_command(
    command: Command,
    timeout: Duration,
) -> Result<RawOutput, ExitReason> {
    run_command_with(command, None, StdinEnd::Close, timeout).await
}

async fn run_command_with(
    mut command: Command,
    stdin: Option<&[u8]>,
    stdin_end: StdinEnd,
    timeout: Duration,
) -> Result<RawOutput, ExitReason> {
    let binary = std::path::PathBuf::from(command.as_std().get_program());
    let binary = binary.as_path();
    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Its own process group, so a timeout or a cancellation can signal
    // everything it started, not just this one PID.
    #[cfg(unix)]
    command.process_group(0);

    let mut child = command.spawn().map_err(|error| {
        ExitReason::Unknown(format!("failed to spawn {}: {error}", binary.display()))
    })?;
    let mut guard = ProcessGroupGuard(child.id());
    let deadline = tokio::time::Instant::now() + timeout;

    let writer = if let Some(payload) = stdin {
        let mut pipe = child
            .stdin
            .take()
            .ok_or_else(|| ExitReason::Unknown("ssh stdin pipe was not created".to_string()))?;
        let payload = payload.to_vec();
        Some(tokio::spawn(async move {
            pipe.write_all(&payload).await?;
            if stdin_end == StdinEnd::HoldOpen {
                // Aborted (dropping the pipe) once the child has exited.
                std::future::pending::<()>().await;
            }
            pipe.shutdown().await
        }))
    } else {
        None
    };
    let mut stdout_reader = drain(child.stdout.take());
    let mut stderr_reader = drain(child.stderr.take());
    let abort_writer = |writer: Option<tokio::task::JoinHandle<std::io::Result<()>>>| {
        if let Some(writer) = writer {
            writer.abort();
        }
    };

    let status = match tokio::time::timeout_at(deadline, child.wait()).await {
        Ok(result) => result.map_err(|error| {
            ExitReason::Unknown(format!("failed to wait for {}: {error}", binary.display()))
        })?,
        Err(_) => {
            kill_one_shot(&mut child, &mut guard).await;
            abort_writer(writer);
            stdout_reader.abort();
            stderr_reader.abort();
            return Err(ExitReason::Timeout);
        }
    };

    // The pipes close once every process holding them is gone. A straggler
    // the one-shot left behind (a `ProxyCommand`, a backgrounded job) can keep
    // them open past the deadline. The leader HAS exited, so its status is the
    // outcome, not a timeout: the straggler is part of the group we started,
    // so it is ended, and the output read so far is what the call returns.
    let finished = tokio::time::timeout_at(deadline, async {
        (&mut stdout_reader.handle).await.ok();
        (&mut stderr_reader.handle).await.ok();
    })
    .await
    .is_ok();
    if finished {
        guard.disarm();
    } else {
        tracing::debug!(
            source = "tunnel_exec",
            "one-shot exited but a process it started still held its pipes; ending its group"
        );
        guard.kill_now();
        // Killing the group closes the pipes; give the readers a bounded
        // moment to see EOF, then keep whatever they have.
        let _ = tokio::time::timeout(KILL_GRACE, async {
            (&mut stdout_reader.handle).await.ok();
            (&mut stderr_reader.handle).await.ok();
        })
        .await;
        stdout_reader.abort();
        stderr_reader.abort();
    }
    let stdout = stdout_reader.take();
    let stderr = stderr_reader.take();

    if let Some(writer) = writer {
        if stdin_end == StdinEnd::HoldOpen {
            // The child is gone; the held pipe has nothing left to do.
            writer.abort();
        } else {
            let written = tokio::time::timeout(KILL_GRACE, writer).await;
            // A child that exits without reading all of its stdin (an auth
            // failure, a remote command that ignores input) makes the write
            // fail with EPIPE; its exit status still says what happened, and
            // discarding it for a stdin error would turn "Permission denied"
            // into an unclassifiable failure. Only a write error on an
            // otherwise successful run is reported.
            let failure = match written {
                Ok(Ok(Ok(()))) => None,
                Ok(Ok(Err(error))) if error.kind() == std::io::ErrorKind::BrokenPipe => None,
                Ok(Ok(Err(error))) => Some(format!("failed to write ssh stdin: {error}")),
                Ok(Err(error)) => Some(format!("stdin writer failed: {error}")),
                Err(_) => Some("stdin writer did not finish".to_string()),
            };
            if let Some(failure) = failure
                && status.success()
            {
                return Err(ExitReason::Unknown(failure));
            }
        }
    }

    Ok(RawOutput {
        status,
        stdout,
        stderr,
    })
}

/// A child pipe being read to EOF on its own task. What it read so far stays
/// readable after the task is aborted (a straggler holding the pipe).
struct Drained {
    handle: tokio::task::JoinHandle<()>,
    buffer: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl Drained {
    fn abort(&self) {
        self.handle.abort();
    }

    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.buffer.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Read a child pipe to EOF on its own task, so the child can never block on
/// a full pipe while we wait for it.
fn drain<R>(pipe: Option<R>) -> Drained
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&buffer);
    let handle = tokio::spawn(async move {
        let Some(mut pipe) = pipe else { return };
        let mut chunk = [0u8; 8192];
        loop {
            match tokio::io::AsyncReadExt::read(&mut pipe, &mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(read) => sink
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend_from_slice(&chunk[..read]),
            }
        }
    });
    Drained { handle, buffer }
}

fn validate_remote_path(path: &str) -> Result<(), ExitReason> {
    let suffix = path.strip_prefix("~/").unwrap_or(path);
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-/".contains(&byte))
    {
        return Err(ExitReason::Unknown(
            "remote path contains unsupported characters".to_string(),
        ));
    }
    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn shell_path(value: &str) -> String {
    value.strip_prefix("~/").map_or_else(
        || shell_quote(value),
        |suffix| format!("$HOME/{}", shell_quote(suffix)),
    )
}

/// Fixtures for proving a one-shot's whole process group dies, shared by
/// this module's tests and the SSH host probe's (`tunnels::commands`).
#[cfg(all(test, unix))]
pub(crate) mod grandchild_fixture {
    use std::time::Duration;

    use crate::test_support::fake_ssh_script;

    /// A fake ssh that forks a grandchild (`sleep 60 &`), records its PID,
    /// and waits on it — the shape of a real `ssh` with a `ProxyCommand`.
    pub(crate) fn forking_ssh(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let marker = crate::test_support::test_temp_root().join(format!("{name}.grandchild.pid"));
        let _ = std::fs::remove_file(&marker);
        let posix = format!("sleep 60 & echo $! > '{}'; wait", marker.display());
        (fake_ssh_script(name, &posix, "exit /b 0"), marker)
    }

    /// The grandchild's PID, once the fake ssh has written it. Setup, not the
    /// behaviour under test, so the bound is generous.
    pub(crate) async fn grandchild_pid(marker: &std::path::Path) -> i32 {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(text) = std::fs::read_to_string(marker)
                && let Ok(pid) = text.trim().parse()
            {
                return pid;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "fake ssh never recorded its grandchild PID at {}",
                marker.display()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Assert `pid` is gone (it is reparented to init/launchd and reaped
    /// there, so allow a moment), killing it if it survived.
    pub(crate) async fn assert_process_gone(pid: i32) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            // SAFETY: signal 0 only probes for existence.
            if unsafe { libc::kill(pid, 0) } != 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // SAFETY: a test-owned `sleep` we deliberately started.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        panic!("the one-shot's grandchild {pid} survived the kill");
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::grandchild_fixture::{assert_process_gone, forking_ssh, grandchild_pid};
    use super::*;
    use crate::test_support::{fail_with_stderr_script, fake_ssh_script, sleep_script};
    use crate::tunnels::classifier::ExitReason;
    use crate::tunnels::profile::TunnelProfile;

    fn profile() -> TunnelProfile {
        TunnelProfile::new("test", "example.com", "alice")
    }

    #[tokio::test]
    async fn ssh_exec_delivers_stdin_and_captures_both_streams() {
        let ssh = fake_ssh_script(
            "exec_captures_streams",
            "read payload; printf 'got:%s' \"$payload\"; printf 'warning' >&2; exit 0",
            "set /p payload=\r\necho got:%payload%\r\necho warning 1>&2\r\nexit /b 0",
        );

        let output = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            Some(b"secret\n"),
            Duration::from_secs(5),
            &ssh,
        )
        .await
        .expect("ssh exec succeeds");

        assert!(output.stdout.contains("got:secret"));
        assert!(output.stderr.contains("warning"));
        assert_eq!(output.code, Some(0));
    }

    #[test]
    fn scp_destination_brackets_only_an_ipv6_host() {
        assert_eq!(
            scp_destination("u", "host.example", "p"),
            "u@host.example:p"
        );
        assert_eq!(scp_destination("u", "10.0.0.1", "p"), "u@10.0.0.1:p");
        assert_eq!(
            scp_destination("u", "2001:db8::1", "p"),
            "u@[2001:db8::1]:p"
        );
        assert_eq!(
            scp_destination("u", "fe80::1%en0", "p"),
            "u@[fe80::1%en0]:p"
        );
    }

    /// Catches: the one-shot ssh and scp destinations lacking `--`, so a
    /// profile user starting with `-` is read as an option.
    #[tokio::test]
    async fn one_shot_ssh_and_scp_put_the_destination_after_double_dash() {
        let script = "printf '%s\\n' \"$@\" > \"$0.log\"; exit 0";
        let batch = "setlocal EnableDelayedExpansion\r\ntype nul > \"%~f0.log\"\r\n:args\r\nif \"%~1\"==\"\" exit /b 0\r\nset \"arg=%~1\"\r\necho(!arg!>>\"%~f0.log\"\r\nshift /1\r\ngoto args";
        let ssh = fake_ssh_script("exec_double_dash_ssh", script, batch);
        let scp = fake_ssh_script("exec_double_dash_scp", script, batch);
        let _ = std::fs::remove_file(format!("{}.log", ssh.display()));
        let _ = std::fs::remove_file(format!("{}.log", scp.display()));
        let mut hostile = profile();
        hostile.ssh.user = "-oProxyCommand=evil".to_string();
        let local_dir = tempfile::tempdir().expect("temp dir");
        let local = local_dir.path().join("bin");
        std::fs::write(&local, b"x").expect("write local");

        scp_push_with_binaries(
            &hostile,
            &local,
            ".cache/tuic/bin",
            Duration::from_secs(5),
            &scp,
            &ssh,
        )
        .await
        .expect("push succeeds");

        let scp_log = std::fs::read_to_string(format!("{}.log", scp.display())).unwrap();
        let scp_args: Vec<_> = scp_log.lines().collect();
        let local_arg = local.to_string_lossy();
        assert!(
            scp_args.windows(3).any(|args| args[0] == "--"
                && args[1] == local_arg
                && args[2].starts_with("-oProxyCommand=evil@example.com:.cache/tuic/bin.tmp-")),
            "scp must take `--`, the local path, then the destination: {scp_log}"
        );
        let ssh_log = std::fs::read_to_string(format!("{}.log", ssh.display())).unwrap();
        let ssh_args: Vec<_> = ssh_log.lines().collect();
        assert!(
            ssh_args
                .windows(3)
                .any(|args| args == ["-T", "--", "-oProxyCommand=evil@example.com"]),
            "{ssh_log}"
        );
    }

    #[tokio::test]
    async fn ssh_exec_classifies_a_failed_process() {
        let failure = fail_with_stderr_script("Permission denied", 255);
        let ssh = fake_ssh_script("exec_auth_failure", &failure, &failure);

        let error = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            None,
            Duration::from_secs(5),
            &ssh,
        )
        .await
        .expect_err("failure is classified");

        assert_eq!(error, ExitReason::AuthFailed);
    }

    #[tokio::test]
    async fn ssh_exec_enforces_its_execution_timeout() {
        let sleep = sleep_script();
        let ssh = fake_ssh_script("exec_timeout", &sleep, &sleep);

        let error = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            None,
            Duration::from_millis(100),
            &ssh,
        )
        .await
        .expect_err("mute process times out");

        assert_eq!(error, ExitReason::Timeout);
    }

    /// Catches: a timed-out one-shot killing only the direct child, so the
    /// `sleep` it forked keeps running (the `sleep 3600` leak class).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_timed_out_one_shot_kills_the_grandchild_it_forked() {
        let (ssh, marker) = forking_ssh("exec_timeout_forks_grandchild");

        let error = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            None,
            Duration::from_secs(2),
            &ssh,
        )
        .await
        .expect_err("a process that never exits times out");

        assert_eq!(error, ExitReason::Timeout);
        let pid = grandchild_pid(&marker).await;
        assert_process_gone(pid).await;
    }

    /// Catches: a cancelled one-shot (its future dropped mid-wait) relying on
    /// `kill_on_drop`, which ends only the direct child.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_cancelled_one_shot_kills_the_grandchild_it_forked() {
        let (ssh, marker) = forking_ssh("exec_cancel_forks_grandchild");
        let task = tokio::spawn({
            let ssh = ssh.clone();
            async move {
                ssh_exec_with_binary(
                    &profile(),
                    "ignored-command",
                    None,
                    Duration::from_secs(120),
                    &ssh,
                )
                .await
            }
        });

        let pid = grandchild_pid(&marker).await;
        task.abort();
        let _ = task.await;
        assert_process_gone(pid).await;
    }

    /// M4: the leader exits 0 but a grandchild it backgrounded keeps the
    /// pipes open past the deadline. The leader's exit is the outcome — Ok,
    /// with the output it wrote — not a Timeout; the straggler, part of the
    /// group we started, is still killed.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_successful_one_shot_whose_grandchild_holds_the_pipes_returns_its_output() {
        let marker = crate::test_support::test_temp_root().join("exec_straggler.grandchild.pid");
        let _ = std::fs::remove_file(&marker);
        let posix = format!(
            "printf 'done-out'; printf 'done-err' >&2; sleep 60 & echo $! > '{}'; exit 0",
            marker.display()
        );
        let ssh = fake_ssh_script("exec_straggler_holds_pipes", &posix, "exit /b 0");
        let started = std::time::Instant::now();

        let output = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            None,
            Duration::from_secs(2),
            &ssh,
        )
        .await
        .expect("the leader exited 0; a straggler is not a timeout");

        assert_eq!(output.stdout, "done-out");
        assert_eq!(output.stderr, "done-err");
        assert_eq!(output.code, Some(0));
        // Bounded: the deadline plus the kill grace, never the straggler's 60 s.
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "{:?}",
            started.elapsed()
        );
        let pid = grandchild_pid(&marker).await;
        assert_process_gone(pid).await;
    }

    /// The leader ignores SIGTERM: the timeout still ends it (SIGKILL to the
    /// group after the grace), reports Timeout, and leaves nothing running.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_timed_out_one_shot_that_ignores_sigterm_is_killed() {
        let marker = crate::test_support::test_temp_root().join("exec_ignores_term.leader.pid");
        let _ = std::fs::remove_file(&marker);
        let posix = format!(
            "trap '' TERM; echo $$ > '{}'; while :; do sleep 1; done",
            marker.display()
        );
        let ssh = fake_ssh_script("exec_ignores_sigterm", &posix, "exit /b 0");

        let error = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            None,
            Duration::from_secs(2),
            &ssh,
        )
        .await
        .expect_err("a leader that never exits times out");

        assert_eq!(error, ExitReason::Timeout);
        let pid = grandchild_pid(&marker).await;
        assert_process_gone(pid).await;
    }

    #[tokio::test]
    async fn a_one_shot_that_cannot_spawn_reports_the_binary() {
        let missing = crate::test_support::test_temp_root().join("no-such-ssh-binary");
        let error = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            None,
            Duration::from_secs(5),
            &missing,
        )
        .await
        .expect_err("a missing binary cannot spawn");

        match error {
            ExitReason::Unknown(message) => {
                assert!(message.starts_with("failed to spawn"), "{message}");
                assert!(message.contains("no-such-ssh-binary"), "{message}");
            }
            other => panic!("expected a spawn failure, got {other:?}"),
        }
    }

    /// Catches a stdin EPIPE replacing the exit classification: the child
    /// fails authentication and exits without reading its input, so writing
    /// a payload larger than a pipe buffer fails with EPIPE — the answer must
    /// still be AuthFailed, not "failed to write ssh stdin".
    #[cfg(unix)]
    #[tokio::test]
    async fn a_stdin_epipe_keeps_the_exit_classification() {
        let failure = fail_with_stderr_script("Permission denied (publickey).", 255);
        let ssh = fake_ssh_script("exec_epipe_auth_failure", &failure, &failure);
        let payload = vec![b'x'; 4 * 1024 * 1024];

        let error = ssh_exec_with_binary(
            &profile(),
            "ignored-command",
            Some(&payload),
            Duration::from_secs(10),
            &ssh,
        )
        .await
        .expect_err("authentication fails");

        assert_eq!(error, ExitReason::AuthFailed);
    }

    /// The daemon request path holds stdin open (stdio forwarding) and still
    /// returns the daemon's answer once ssh exits; a forward that never ends
    /// times out instead of hanging on the held pipe.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_daemon_request_returns_the_answer_and_times_out_a_mute_forward() {
        let ssh_params = crate::ssh_connection::SshConnectionParams::new("example.com", "alice");
        let answering = fake_ssh_script(
            "daemon_request_answers",
            "read request; printf 'HTTP/1.1 200 OK\\r\\n\\r\\n%s' \"$request\"; exit 0",
            "exit /b 0",
        );
        let output = ssh_daemon_request_with_binary(
            &ssh_params,
            9877,
            b"GET /health\n",
            Duration::from_secs(10),
            &answering,
        )
        .await
        .expect("the forward answered");
        assert!(output.stdout.ends_with("GET /health"), "{output:?}");

        let mute = fake_ssh_script("daemon_request_mute", &sleep_script(), "exit /b 0");
        let error = ssh_daemon_request_with_binary(
            &ssh_params,
            9877,
            b"GET /health\n",
            Duration::from_millis(500),
            &mute,
        )
        .await
        .expect_err("a forward that never ends times out");
        assert_eq!(error, ExitReason::Timeout);
    }

    #[tokio::test]
    async fn scp_push_stages_then_promotes_the_remote_file() {
        let scp = fake_ssh_script(
            "scp_stages_upload",
            "printf '%s\\n' \"$*\" > \"$0.log\"; exit 0",
            "echo %* > \"%~f0.log\"\r\nexit /b 0",
        );
        let ssh = fake_ssh_script(
            "scp_promotes_upload",
            "printf '%s\\n' \"$*\" > \"$0.log\"; exit 0",
            "echo %* > \"%~f0.log\"\r\nexit /b 0",
        );
        let local_dir = tempfile::tempdir().expect("temp local file directory");
        let local = local_dir.path().join("tuic-remote");
        std::fs::write(&local, b"binary").expect("write local file");
        let _ = std::fs::remove_file(format!("{}.log", scp.display()));
        let _ = std::fs::remove_file(format!("{}.log", ssh.display()));

        scp_push_with_binaries(
            &profile(),
            &local,
            ".cache/tuic/tuic-remote",
            Duration::from_secs(5),
            &scp,
            &ssh,
        )
        .await
        .expect("push succeeds");

        let scp_args =
            std::fs::read_to_string(format!("{}.log", scp.display())).expect("scp invocation log");
        assert!(scp_args.contains(".cache/tuic/tuic-remote.tmp-"));
        assert!(!scp_args.ends_with(".cache/tuic/tuic-remote\n"));
        let ssh_args =
            std::fs::read_to_string(format!("{}.log", ssh.display())).expect("ssh invocation log");
        assert!(ssh_args.contains("mv -f"));
        assert!(ssh_args.contains("chmod 755"));
        assert!(ssh_args.contains(".cache/tuic/tuic-remote.tmp-"));
    }

    #[tokio::test]
    async fn failed_scp_never_promotes_the_remote_file() {
        let failure = fail_with_stderr_script("Connection refused", 255);
        let scp = fake_ssh_script("scp_fails", &failure, &failure);
        let ssh = fake_ssh_script(
            "scp_must_not_promote",
            "printf called > \"$0.log\"; exit 0",
            "echo called > \"%~f0.log\"\r\nexit /b 0",
        );
        let local_dir = tempfile::tempdir().expect("temp local file directory");
        let local = local_dir.path().join("tuic-remote");
        std::fs::write(&local, b"binary").expect("write local file");
        let ssh_log = format!("{}.log", ssh.display());
        let _ = std::fs::remove_file(&ssh_log);

        let error = scp_push_with_binaries(
            &profile(),
            &local,
            ".cache/tuic/tuic-remote",
            Duration::from_secs(5),
            &scp,
            &ssh,
        )
        .await
        .expect_err("scp failure is returned");

        assert_eq!(error, ExitReason::ConnectionRefused);
        assert!(!std::path::Path::new(&ssh_log).exists());
    }
}
