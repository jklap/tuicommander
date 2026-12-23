use super::*;
use crate::github_pr_api::{PrApi, graphql_pages};
use serde_json::{Value, json};
use std::sync::Mutex;

// The recorded merged-PR nodes provide the schema; local stub effects substitute
// a local branch/head and pagination controls so no remote Git fetch is needed.
struct Stub {
    pages: Mutex<std::collections::VecDeque<Result<Value, String>>>,
    cursors: Mutex<Vec<Value>>,
}

impl Stub {
    fn new(pages: Vec<Result<Value, String>>) -> Self {
        Self {
            pages: Mutex::new(pages.into()),
            cursors: Mutex::new(Vec::new()),
        }
    }
}

impl PrApi for Stub {
    fn graphql(
        &self,
        _: &str,
        variables: Value,
    ) -> impl std::future::Future<Output = Result<Value, String>> + Send {
        self.cursors
            .lock()
            .unwrap()
            .push(variables["endCursor"].clone());
        std::future::ready(
            self.pages
                .lock()
                .unwrap()
                .pop_front()
                .expect("bounded requests"),
        )
    }

    fn rest(
        &self,
        _: &str,
        _: &str,
        _: Value,
    ) -> impl std::future::Future<Output = Result<Value, String>> + Send {
        std::future::ready(Err("merged PR proof must use GraphQL".to_string()))
    }
}

fn page(nodes: Value, next: bool, cursor: Value) -> Value {
    json!({"data":{"repository":{"pullRequests":{
        "nodes":nodes,"pageInfo":{"hasNextPage":next,"endCursor":cursor}
    }}}})
}

fn merged_node(tip: &str) -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../fixtures/github-review/threads-recorded.json"
    ))
    .unwrap();
    let mut node = recorded["data"]["repository"]["pullRequests"]["nodes"][0].clone();
    node["state"] = json!("MERGED");
    node["headRefName"] = json!("feature");
    node["headRefOid"] = json!(tip);
    node
}

// Catches: stopping after page 1, losing the cursor, or failing to restore the
// full response expected by the unchanged ancestry verifier.
#[tokio::test]
async fn merged_pr_proof_reads_second_page_and_proves_only_the_recorded_tip() {
    let repo = tuic_git::test_fixtures::setup_test_repo();
    let tip = git_cmd(repo.path())
        .args(["rev-parse", "HEAD"])
        .run()
        .unwrap()
        .stdout
        .trim()
        .to_owned();
    let api = Stub::new(vec![
        Ok(page(json!([]), true, json!("page-2"))),
        Ok(page(json!([merged_node(&tip)]), false, Value::Null)),
    ]);
    assert_eq!(
        query_merged_github_pr_with(&api, json!({}), repo.path(), "feature", &tip).await,
        Some(true)
    );
    assert_eq!(
        *api.cursors.lock().unwrap(),
        vec![Value::Null, json!("page-2")]
    );
    let api = Stub::new(vec![Ok(page(
        json!([merged_node(&tip)]),
        false,
        Value::Null,
    ))]);
    assert_eq!(
        query_merged_github_pr_with(&api, json!({}), repo.path(), "other-branch", &tip).await,
        Some(false)
    );
}

// Catches: returning/caching a partial answer after page 2 fails, including when
// page 1 already contains a matching merged PR.
#[test]
fn merged_pr_proof_page_two_error_is_unknown_and_never_cached() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let repo = tuic_git::test_fixtures::setup_test_repo();
    let tip = git_cmd(repo.path())
        .args(["rev-parse", "HEAD"])
        .run()
        .unwrap()
        .stdout
        .trim()
        .to_owned();
    let cache = moka::sync::Cache::builder().max_capacity(8).build();
    let failures = moka::sync::Cache::builder().max_capacity(8).build();
    for nodes in [json!([]), json!([merged_node(&tip)])] {
        let api = Stub::new(vec![
            Ok(page(nodes, true, json!("page-2"))),
            Err("page 2 unavailable".into()),
        ]);
        let answer = runtime.block_on(query_merged_github_pr_with(
            &api,
            json!({}),
            repo.path(),
            "feature",
            &tip,
        ));
        assert_eq!(answer, None);
        assert!(!cached_pr_proof(
            &cache,
            &failures,
            repo.path(),
            "feature",
            &tip,
            || answer
        ));
        assert_eq!(
            cache.get(&(repo.path().to_owned(), "feature".into(), tip.clone())),
            None
        );
    }
}

// Catches: accepting malformed or looping pagination as a definitive negative
// answer, or silently treating a page-cap truncation as a complete response.
#[tokio::test]
async fn graphql_pages_rejects_incomplete_and_cyclic_connections() {
    let continuing = page(json!([]), true, json!("cursor"));
    for (pages, cap) in [
        (vec![Ok(continuing.clone())], 1),
        (vec![Ok(page(json!([]), true, Value::Null))], 10),
        (vec![Ok(continuing.clone()), Ok(continuing)], 10),
        (
            vec![Ok(
                json!({"data":{"repository":{"pullRequests":{"nodes":[]}}}}),
            )],
            10,
        ),
        (
            vec![Ok(
                json!({"data":{"repository":{"pullRequests":{"nodes":[],"pageInfo":{"hasNextPage":false}}}},"errors":[{"message":"partial failure"}]}),
            )],
            10,
        ),
    ] {
        assert!(
            graphql_pages(
                &Stub::new(pages),
                "query",
                json!({}),
                "/data/repository/pullRequests",
                cap
            )
            .await
            .is_err()
        );
    }
}

// Catches: running Handle::block_on on a runtime worker rather than on the
// caller's blocking thread. An isolated repo with no remote fails closed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn merged_pr_proof_closure_runs_on_spawn_blocking_without_panic() {
    let repo = tuic_git::test_fixtures::setup_test_repo();
    let _config = crate::config::set_config_dir_override(repo.path().join("config"));
    let state = Arc::new(crate::state::tests_support::make_test_app_state_in(
        repo.path(),
    ));
    let proof = pr_proof(state, tokio::runtime::Handle::current());
    assert!(
        !tokio::task::spawn_blocking(move || proof(repo.path(), "feature", "tip"))
            .await
            .unwrap()
    );
}

fn poller_pr(branch: &str, state: &str, tip: &str) -> crate::github::BranchPrStatus {
    crate::github::BranchPrStatus {
        branch: branch.into(),
        number: 42,
        title: "Feature".into(),
        state: state.into(),
        url: String::new(),
        additions: 0,
        deletions: 0,
        checks: crate::github::CheckSummary {
            passed: 0,
            failed: 0,
            pending: 0,
            total: 0,
        },
        author: "author".into(),
        commits: 1,
        mergeable: "UNKNOWN".into(),
        merge_state_status: String::new(),
        review_decision: String::new(),
        viewer_did_approve: false,
        labels: vec![],
        is_draft: false,
        base_ref_name: "main".into(),
        is_cross_repository: false,
        head_ref_oid: tip.into(),
        created_at: String::new(),
        updated_at: String::new(),
        merge_readiness: None,
        conflict_state: crate::github::ConflictState::Clear,
        merge_commit_allowed: true,
        squash_merge_allowed: true,
        rebase_merge_allowed: true,
        unresolved_threads: 0,
        unresolved_threads_truncated: false,
        base_repo: String::new(),
        head_repo: String::new(),
    }
}

// Catches: a GraphQL call when the poller already knows the PR is merged; also a
// poller hit for another tip or a still-open PR inventing merged status.
#[tokio::test]
async fn merged_proof_hits_poller_state_without_graphql() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    crate::github_poller::ensure_polling(&state, vec![], String::new(), false);
    let previous = Arc::clone(&state.github.poller.lock().as_ref().unwrap().previous_prs);
    previous.write().insert(
        "/repo".into(),
        HashMap::from([
            ("merged".into(), poller_pr("merged", "MERGED", "tip")),
            ("open".into(), poller_pr("open", "OPEN", "tip")),
        ]),
    );
    let repo = Path::new("/repo");
    let network = std::cell::Cell::new(0);
    let ask = |branch: &str, tip: &str| {
        proof_lookup(&state, repo, branch, tip, || {
            network.set(network.get() + 1);
            Some(false)
        })
    };
    assert_eq!(ask("merged", "tip"), Some(true));
    assert_eq!(network.get(), 0, "the poller answered; no network call");
    assert_eq!(ask("merged", "other-tip"), Some(false));
    assert_eq!(ask("open", "tip"), Some(false));
    assert_eq!(network.get(), 2, "only poller misses reach the network");
}

// Catches: a retry on every repo-changed after a failed lookup, and a failure
// remembered past its 60 s window or as if it were a definitive answer.
#[test]
fn failed_lookup_is_cached_briefly() {
    let proofs = moka::sync::Cache::builder().max_capacity(8).build();
    let failures = moka::sync::Cache::builder()
        .max_capacity(8)
        .time_to_live(Duration::from_millis(50))
        .build();
    let repo = Path::new("/repo");
    let calls = std::cell::Cell::new(0);
    let ask = |answer: Option<bool>| {
        cached_pr_proof(&proofs, &failures, repo, "branch", "tip", || {
            calls.set(calls.get() + 1);
            answer
        })
    };
    assert!(!ask(None));
    assert!(!ask(Some(true)), "a repo-changed storm must not retry");
    assert_eq!(calls.get(), 1);
    std::thread::sleep(Duration::from_millis(80));
    assert!(
        ask(Some(true)),
        "the failure expired and the lookup retried"
    );
    assert_eq!(calls.get(), 2);
    assert!(ask(None), "a definitive answer is still reused");
    assert_eq!(calls.get(), 2);
}

fn preflight_state(repo: &Path) -> Arc<AppState> {
    Arc::new(crate::state::tests_support::make_test_app_state_in(repo))
}

// Catches: the removal preflight asking GitHub again for a tip that monitoring
// already proved merged. The auto-archive sweep re-inspects every kept merged
// worktree each 10 minutes; measured 2026-12-05 at 51 GraphQL requests/hour.
// The test repo has no remote, so a network lookup fails closed to `false`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removal_preflight_reuses_cached_positive_proof() {
    let repo = tuic_git::test_fixtures::setup_test_repo();
    let _config = crate::config::set_config_dir_override(repo.path().join("config"));
    let path = repo.path().to_path_buf();
    PR_PROOFS.insert((path.clone(), "proven".into(), "tip".into()), true);
    PR_PROOFS.insert((path.clone(), "unproven".into(), "tip".into()), false);
    let proof = pr_proof(preflight_state(&path), tokio::runtime::Handle::current());
    let (proven, other_tip, unproven) = tokio::task::spawn_blocking(move || {
        (
            proof(&path, "proven", "tip"),
            proof(&path, "proven", "other-tip"),
            proof(&path, "unproven", "tip"),
        )
    })
    .await
    .unwrap();
    assert!(proven, "a merged PR at this tip cannot become unmerged");
    assert!(!other_tip, "a proof binds one tip only");
    assert!(!unproven, "a cached negative is not a proof");
}

// Catches: the preflight ignoring the PR the poller already holds as merged
// at this tip, and paying a GraphQL request for it. Current-thread runtime, as in
// `merged_proof_hits_poller_state_without_graphql`: the poll loop must not run
// and replace the seeded state. A miss would reach `block_on` and panic here.
#[tokio::test]
async fn removal_preflight_uses_poller_merged_state() {
    let repo = tuic_git::test_fixtures::setup_test_repo();
    let _config = crate::config::set_config_dir_override(repo.path().join("config"));
    let path = repo.path().to_path_buf();
    let state = preflight_state(&path);
    crate::github_poller::ensure_polling(&state, vec![], String::new(), false);
    let previous = Arc::clone(&state.github.poller.lock().as_ref().unwrap().previous_prs);
    previous.write().insert(
        path.to_string_lossy().into_owned(),
        HashMap::from([("merged".into(), poller_pr("merged", "MERGED", "tip"))]),
    );
    let proof = pr_proof(state, tokio::runtime::Handle::current());
    assert!(proof(&path, "merged", "tip"));
}

// Catches: a negative or a failed lookup reused by the removal preflight, which
// would hide a PR merged seconds ago; and a positive answer not stored, so the
// next sweep asks again.
#[test]
fn preflight_proof_reuses_only_positive_answers() {
    let cache = moka::sync::Cache::builder().max_capacity(8).build();
    let repo = Path::new("/repo");
    let calls = std::cell::Cell::new(0);
    let ask = |answer: Option<bool>| {
        preflight_pr_proof(&cache, repo, "branch", "tip", || {
            calls.set(calls.get() + 1);
            answer
        })
    };
    assert!(!ask(Some(false)));
    assert!(!ask(None));
    assert_eq!(calls.get(), 2, "negatives and failures are asked fresh");
    assert!(ask(Some(true)));
    assert!(
        ask(Some(false)),
        "the stored positive answers without a lookup"
    );
    assert_eq!(calls.get(), 3);
}

// Catches: a positive proof stored in a cache the removal preflight never reads
// back. After the first startup poll the poller drops merged PRs, so the poller
// answer is gone by the next sweep; only the stored proof keeps the preflight
// from asking GitHub again.
#[tokio::test]
async fn removal_preflight_keeps_poller_proof_after_poller_forgets_it() {
    let repo = tuic_git::test_fixtures::setup_test_repo();
    let _config = crate::config::set_config_dir_override(repo.path().join("config"));
    let path = repo.path().to_path_buf();
    let state = preflight_state(&path);
    crate::github_poller::ensure_polling(&state, vec![], String::new(), false);
    let previous = Arc::clone(&state.github.poller.lock().as_ref().unwrap().previous_prs);
    previous.write().insert(
        path.to_string_lossy().into_owned(),
        HashMap::from([("forgotten".into(), poller_pr("forgotten", "MERGED", "tip"))]),
    );
    let proof = pr_proof(state, tokio::runtime::Handle::current());
    assert!(proof(&path, "forgotten", "tip"), "poller proves the tip");
    previous.write().clear();
    assert!(
        proof(&path, "forgotten", "tip"),
        "the stored proof answers once the poller forgot the PR"
    );
}

// Catches: a proof for one repository authorising removal in another checkout
// that shares a branch name and tip (clones, forks, a path reused for another
// remote).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removal_preflight_proof_binds_the_repository() {
    let proven_repo = tuic_git::test_fixtures::setup_test_repo();
    let other_repo = tuic_git::test_fixtures::setup_test_repo();
    let _config = crate::config::set_config_dir_override(proven_repo.path().join("config"));
    let proven = proven_repo.path().to_path_buf();
    let other = other_repo.path().to_path_buf();
    PR_PROOFS.insert((proven.clone(), "shared".into(), "tip".into()), true);
    let proof = pr_proof(preflight_state(&proven), tokio::runtime::Handle::current());
    let (own, foreign) = tokio::task::spawn_blocking(move || {
        (
            proof(&proven, "shared", "tip"),
            proof(&other, "shared", "tip"),
        )
    })
    .await
    .unwrap();
    assert!(own);
    assert!(!foreign, "a proof binds one repository only");
}

// Catches: a positive proof expiring with the 5-minute negative window, before
// the auto-archive sweep re-inspects a kept merged worktree (10 minutes), so the
// preflight asks GitHub again on every sweep.
#[test]
fn positive_pr_proof_outlives_the_archive_reinspection() {
    let reinspect = Duration::from_secs(10 * 60);
    assert!(pr_proof_ttl(true) > reinspect);
    assert_eq!(pr_proof_ttl(false), PR_PROOF_TTL);
    let expiry = PrProofExpiry;
    let key = (PathBuf::from("/repo"), "b".to_string(), "t".to_string());
    let now = std::time::Instant::now();
    use moka::Expiry;
    assert_eq!(
        expiry.expire_after_create(&key, &true, now),
        Some(pr_proof_ttl(true))
    );
    assert_eq!(
        expiry.expire_after_update(&key, &false, now, Some(pr_proof_ttl(true))),
        Some(PR_PROOF_TTL),
        "a replaced answer takes its own window"
    );
}

// ---------------------------------------------------------------------------
// A fork's PR is merged in the upstream: the proof must ask there too
// ---------------------------------------------------------------------------

mod upstream {
    use super::*;

    fn merged(number: u64, branch: &str, head: &str) -> Value {
        json!({"data": {"repository": {"pullRequests": {
            "nodes": [{"number": number, "state": "MERGED", "headRefName": branch, "headRefOid": head}],
            "pageInfo": {"hasNextPage": false, "endCursor": null}
        }}}})
    }

    fn empty() -> Value {
        json!({"data": {"repository": {"pullRequests": {
            "nodes": [], "pageInfo": {"hasNextPage": false, "endCursor": null}
        }}}})
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let out = tuic_ipc::process::background_command("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// A checkout with `origin` = the fork and, optionally, an `upstream` remote.
    fn checkout(with_upstream: bool) -> (tempfile::TempDir, String) {
        let repo = crate::state::tests_support::create_temp_git_repo();
        git(
            repo.path(),
            &["remote", "add", "origin", "https://github.com/me/hello.git"],
        );
        if with_upstream {
            git(
                repo.path(),
                &[
                    "remote",
                    "add",
                    "upstream",
                    "https://github.com/org/hello.git",
                ],
            );
        }
        let tip = String::from_utf8(
            tuic_ipc::process::background_command("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(repo.path())
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string();
        (repo, tip)
    }

    /// `answer(owner)` is the GraphQL body for that repository's merged PRs.
    async fn ask(
        repo: &tempfile::TempDir,
        tip: &str,
        answer: impl Fn(&str) -> Value + Send + Sync + 'static,
    ) -> (Option<bool>, Vec<String>) {
        let scratch = tempfile::tempdir_in(crate::test_support::test_temp_root()).unwrap();
        let _config = crate::config::set_config_dir_override(scratch.path().join("config"));
        std::fs::create_dir_all(scratch.path().join("config")).unwrap();
        let mut fixture = crate::github::partial_tests::PollHttpFixture::with_response(move |r| {
            answer(r["variables"]["owner"].as_str().unwrap_or(""))
        })
        .await;
        let got = query_merged_github_pr(
            &fixture.state,
            repo.path(),
            "feature",
            tip,
            Origin::interactive("test"),
        )
        .await;
        let mut owners = Vec::new();
        while let Ok(request) = fixture.requests.try_recv() {
            owners.push(
                request["variables"]["owner"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            );
        }
        fixture.close().await;
        (got, owners)
    }

    // Catches: a branch whose PR was merged upstream never being provably integrated, so its
    // worktree/branch could never be cleaned up.
    #[tokio::test]
    async fn a_pr_merged_upstream_proves_the_tip() {
        let (repo, tip) = checkout(true);
        let head = tip.clone();
        let (got, owners) = ask(&repo, &tip, move |owner| {
            if owner == "org" {
                merged(7, "feature", &head)
            } else {
                empty()
            }
        })
        .await;
        assert_eq!(got, Some(true));
        assert!(owners.contains(&"org".to_string()), "{owners:?}");
    }

    // Catches: the new lookup regressing the ordinary case (merged in the bound repo).
    #[tokio::test]
    async fn a_pr_merged_in_the_bound_repo_still_proves_the_tip() {
        let (repo, tip) = checkout(true);
        let head = tip.clone();
        let (got, _) = ask(&repo, &tip, move |owner| {
            if owner == "me" {
                merged(7, "feature", &head)
            } else {
                empty()
            }
        })
        .await;
        assert_eq!(got, Some(true));
    }

    // Catches: another contributor's same-named upstream branch forging a proof.
    #[tokio::test]
    async fn an_upstream_pr_with_a_different_head_proves_nothing() {
        let (repo, tip) = checkout(true);
        let (got, owners) = ask(&repo, &tip, |owner| {
            if owner == "org" {
                merged(7, "feature", &"1".repeat(40))
            } else {
                empty()
            }
        })
        .await;
        assert_eq!(got, Some(false));
        assert_eq!(owners.len(), 2, "both repositories were asked: {owners:?}");
    }

    // Catches: an unreadable upstream being cached as a definite "not merged".
    #[tokio::test]
    async fn an_unanswered_upstream_is_unknown_not_false() {
        let (repo, tip) = checkout(true);
        let (got, _) = ask(&repo, &tip, |owner| {
            if owner == "org" {
                json!({"errors": [{"type": "NOT_FOUND", "message": "nope"}], "data": {"repository": null}})
            } else {
                empty()
            }
        })
        .await;
        assert_eq!(got, None);
    }

    // Catches: ordinary single-repo checkouts paying a second request.
    #[tokio::test]
    async fn a_checkout_with_nothing_upstream_asks_one_repository() {
        let (repo, tip) = checkout(false);
        let (got, owners) = ask(&repo, &tip, |_| empty()).await;
        assert_eq!(got, Some(false));
        assert_eq!(owners, ["me"]);
    }
}
