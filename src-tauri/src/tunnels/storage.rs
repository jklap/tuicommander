use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};

use super::profile::TunnelProfile;

pub struct ProfileStore;

impl ProfileStore {
    /// Load all profiles from both global and per-repo scope.
    /// Per-repo profiles override global profiles with the same id.
    pub fn load_all(app_data_dir: &Path, repo_dir: Option<&Path>) -> Result<Vec<TunnelProfile>> {
        let mut profiles: HashMap<String, TunnelProfile> = HashMap::new();

        // Load global profiles first.
        let global_dir = app_data_dir.join("tunnels");
        if global_dir.exists() {
            for entry in std::fs::read_dir(&global_dir)
                .with_context(|| format!("reading global tunnels dir {:?}", global_dir))?
            {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                    let Some(profile) = Self::read_profile_or_skip(&path) else {
                        continue;
                    };
                    profiles.insert(profile.id.clone(), profile);
                }
            }
        }

        // Load per-repo profiles, overriding any global profile with the same id.
        if let Some(repo) = repo_dir {
            let repo_tunnel_dir = repo.join(".tuic").join("tunnels");
            if repo_tunnel_dir.exists() {
                for entry in std::fs::read_dir(&repo_tunnel_dir)
                    .with_context(|| format!("reading repo tunnels dir {:?}", repo_tunnel_dir))?
                {
                    let entry = entry?;
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("toml") {
                        let Some(profile) = Self::read_profile_or_skip(&path) else {
                            continue;
                        };
                        profiles.insert(profile.id.clone(), profile);
                    }
                }
            }
        }

        Ok(profiles.into_values().collect())
    }

    /// Save a profile to the global scope.
    pub fn save(app_data_dir: &Path, profile: &TunnelProfile) -> Result<()> {
        let dir = app_data_dir.join("tunnels");
        Self::write_profile(&dir, profile)
    }

    /// Save a profile to a per-repo scope.
    pub fn save_repo(repo_dir: &Path, profile: &TunnelProfile) -> Result<()> {
        let dir = repo_dir.join(".tuic").join("tunnels");
        Self::write_profile(&dir, profile)
    }

    /// Delete a profile by id (checks repo scope first, then global).
    /// Returns true if a file was deleted, false if the id was not found.
    pub fn delete(app_data_dir: &Path, repo_dir: Option<&Path>, id: &str) -> Result<bool> {
        validate_id(id)?;
        // Check repo scope first.
        if let Some(repo) = repo_dir {
            let path = repo
                .join(".tuic")
                .join("tunnels")
                .join(format!("{id}.toml"));
            if path.exists() {
                std::fs::remove_file(&path)
                    .with_context(|| format!("deleting repo profile {:?}", path))?;
                return Ok(true);
            }
        }

        // Then check global scope.
        let path = app_data_dir.join("tunnels").join(format!("{id}.toml"));
        if path.exists() {
            std::fs::remove_file(&path)
                .with_context(|| format!("deleting global profile {:?}", path))?;
            return Ok(true);
        }

        Ok(false)
    }

    /// Rewrite every global `<app_data_dir>/tunnels/*.toml` still in the
    /// pre-nested flat shape (`host`/`port`/`user`/`identity_file` + `[options]`)
    /// to the nested `[ssh]` one, once. Returns the backups it wrote, one per
    /// rewritten profile; an already-nested profile is never touched, so a
    /// second run returns nothing and writes nothing.
    ///
    /// Each original is kept verbatim as `<id>.toml.pre-nested-ssh-<UTC>.bak`
    /// (not `*.toml`, so it is never loaded as a profile) before the profile is
    /// atomically replaced. A rewrite that would not parse as a `TunnelProfile`
    /// is skipped and reported, leaving that file as it was; the readers still
    /// accept the flat shape, so a skipped file keeps working.
    ///
    /// Per-repo `<repo>/.tuic/tunnels/*.toml` profiles are deliberately NOT
    /// rewritten here: they live inside the user's repository (possibly
    /// committed and shared with older builds), so they stay as they are until
    /// someone saves them.
    pub fn migrate_legacy_global_profiles(app_data_dir: &Path) -> Result<Vec<std::path::PathBuf>> {
        let dir = app_data_dir.join("tunnels");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut backups = Vec::new();
        let mut failures = Vec::new();
        for entry in
            std::fs::read_dir(&dir).with_context(|| format!("reading tunnels dir {:?}", dir))?
        {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            match Self::migrate_legacy_profile_file(&path) {
                Ok(Some(backup)) => backups.push(backup),
                Ok(None) => {}
                Err(e) => failures.push(format!("{}: {e}", path.display())),
            }
        }
        if !failures.is_empty() {
            anyhow::bail!(
                "{} tunnel profile(s) left unmigrated: {}",
                failures.len(),
                failures.join("; ")
            );
        }
        Ok(backups)
    }

    fn migrate_legacy_profile_file(
        path: &Path,
    ) -> std::result::Result<Option<std::path::PathBuf>, String> {
        let original = std::fs::read(path).map_err(|e| format!("read failed: {e}"))?;
        let text = std::str::from_utf8(&original).map_err(|e| format!("not UTF-8: {e}"))?;
        let mut doc: toml::Table =
            toml::from_str(text).map_err(|e| format!("parse failed: {e}"))?;
        if !super::profile::migrate_legacy_toml(&mut doc)? {
            return Ok(None);
        }
        let migrated = toml::to_string(&doc).map_err(|e| format!("serialize failed: {e}"))?;
        toml::from_str::<TunnelProfile>(&migrated)
            .map_err(|e| format!("the rewritten profile would not load: {e}"))?;
        crate::ssh_connection::legacy::backup_then_replace(path, &original, migrated.as_bytes())
            .map(Some)
    }

    fn read_profile(path: &Path) -> Result<TunnelProfile> {
        let content =
            std::fs::read_to_string(path).with_context(|| format!("reading profile {:?}", path))?;
        toml::from_str(&content).with_context(|| format!("parsing profile {:?}", path))
    }

    /// Write a profile atomically: write to a temp file in the same directory, then rename.
    /// One unreadable file must not hide every other profile (review #143).
    fn read_profile_or_skip(path: &Path) -> Option<TunnelProfile> {
        match Self::read_profile(path) {
            Ok(profile) => Some(profile),
            Err(e) => {
                tracing::warn!(source = "tunnels", path = ?path, "skipping malformed tunnel profile: {e:#}");
                None
            }
        }
    }

    fn write_profile(dir: &Path, profile: &TunnelProfile) -> Result<()> {
        validate_id(&profile.id)?;
        std::fs::create_dir_all(dir)
            .with_context(|| format!("creating tunnels directory {:?}", dir))?;

        let content = toml::to_string(profile).with_context(|| "serializing profile to TOML")?;

        // Write to a temp file in the same directory so rename is atomic (same filesystem).
        let tmp_path = dir.join(format!(".{}.tmp", profile.id));
        std::fs::write(&tmp_path, &content)
            .with_context(|| format!("writing temp profile {:?}", tmp_path))?;

        let final_path = dir.join(format!("{}.toml", profile.id));
        std::fs::rename(&tmp_path, &final_path)
            .with_context(|| format!("renaming {:?} to {:?}", tmp_path, final_path))?;

        Ok(())
    }
}

/// An id becomes a file name: refuse anything that could leave the tunnels directory
/// (review #138). Allowed: letters, digits, `_`, `-` and non-leading `.`.
fn validate_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if ok {
        Ok(())
    } else {
        anyhow::bail!("invalid tunnel profile id {id:?}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::tunnels::profile::TunnelProfile;

    fn make_profile(name: &str) -> TunnelProfile {
        TunnelProfile::new(name, "example.com", "alice")
    }

    fn app_data(tmp: &TempDir) -> PathBuf {
        tmp.path().join("app_data")
    }

    fn repo_dir(tmp: &TempDir) -> PathBuf {
        tmp.path().join("repo")
    }

    #[test]
    fn save_and_load_round_trip() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);

        let mut profile = make_profile("staging");
        profile.ssh.port = 2222;
        profile.ssh.identity_file = Some(PathBuf::from("/home/alice/.ssh/id_ed25519"));

        ProfileStore::save(&app, &profile).unwrap();
        let profiles = ProfileStore::load_all(&app, None).unwrap();

        assert_eq!(profiles.len(), 1);
        let loaded = &profiles[0];
        assert_eq!(loaded.id, profile.id);
        assert_eq!(loaded.name, profile.name);
        assert_eq!(loaded.ssh.host, profile.ssh.host);
        assert_eq!(loaded.ssh.port, profile.ssh.port);
        assert_eq!(loaded.ssh.user, profile.ssh.user);
        assert_eq!(loaded.ssh.identity_file, profile.ssh.identity_file);
    }

    #[test]
    fn load_all_missing_directory_returns_empty() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);

        let profiles = ProfileStore::load_all(&app, None).unwrap();
        assert!(profiles.is_empty());
    }

    #[test]
    fn repo_profile_overrides_global_same_id() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);
        let repo = repo_dir(&tmp);

        let mut global_profile = make_profile("global-name");
        ProfileStore::save(&app, &global_profile).unwrap();

        // Same id, different name — repo version should win.
        global_profile.name = "repo-name".to_string();
        ProfileStore::save_repo(&repo, &global_profile).unwrap();

        let profiles = ProfileStore::load_all(&app, Some(&repo)).unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].name, "repo-name");
    }

    #[test]
    fn delete_removes_file_and_returns_true() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);

        let profile = make_profile("to-delete");
        ProfileStore::save(&app, &profile).unwrap();

        let deleted = ProfileStore::delete(&app, None, &profile.id).unwrap();
        assert!(deleted);

        let profiles = ProfileStore::load_all(&app, None).unwrap();
        assert!(profiles.is_empty());
    }

    /// Catches (review #138): an id from the HTTP delete route being joined into
    /// the path unchecked, so `../victim` removes `<app data>/victim.toml`.
    #[test]
    fn delete_cannot_leave_the_tunnels_directory() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);
        let repo = repo_dir(&tmp);
        ProfileStore::save(&app, &make_profile("keep")).unwrap();
        let victim = app.join("victim.toml");
        std::fs::write(&victim, "precious").unwrap();
        let repo_victim = repo.join(".tuic").join("victim.toml");
        std::fs::create_dir_all(repo_victim.parent().unwrap()).unwrap();
        std::fs::write(&repo_victim, "precious").unwrap();

        for id in ["../victim", "..\\victim", "a/../../victim"] {
            assert!(ProfileStore::delete(&app, Some(&repo), id).is_err(), "{id}");
        }
        assert!(victim.exists(), "a file outside tunnels/ was deleted");
        assert!(
            repo_victim.exists(),
            "a file outside .tuic/tunnels/ was deleted"
        );
    }

    /// Catches (review #143): one malformed profile file failing list and start
    /// for every other profile.
    #[test]
    fn a_malformed_profile_file_does_not_hide_the_others() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);
        let good = make_profile("good");
        ProfileStore::save(&app, &good).unwrap();
        std::fs::write(app.join("tunnels").join("broken.toml"), "not = [valid").unwrap();

        let profiles = ProfileStore::load_all(&app, None).unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, good.id);
    }

    #[test]
    fn delete_nonexistent_returns_false() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);

        let result = ProfileStore::delete(&app, None, "no-such-id").unwrap();
        assert!(!result);
    }

    #[test]
    fn atomic_write_file_exists_after_save() {
        // Verifies that once save() returns Ok, the file is visible and readable.
        // True atomic rename ensures no partial-write state is ever visible.
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);

        let profile = make_profile("atomic-test");
        ProfileStore::save(&app, &profile).unwrap();

        let path = app.join("tunnels").join(format!("{}.toml", profile.id));
        assert!(path.exists(), "profile file must exist after save");

        // Confirm it's readable and valid.
        let content = std::fs::read_to_string(&path).unwrap();
        let parsed: TunnelProfile = toml::from_str(&content).unwrap();
        assert_eq!(parsed.id, profile.id);
    }

    #[test]
    fn multiple_profiles_saved_and_loaded() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);

        let p1 = make_profile("alpha");
        let p2 = make_profile("beta");
        let p3 = make_profile("gamma");

        ProfileStore::save(&app, &p1).unwrap();
        ProfileStore::save(&app, &p2).unwrap();
        ProfileStore::save(&app, &p3).unwrap();

        let mut profiles = ProfileStore::load_all(&app, None).unwrap();
        profiles.sort_by(|a, b| a.name.cmp(&b.name));

        assert_eq!(profiles.len(), 3);
        assert_eq!(profiles[0].name, "alpha");
        assert_eq!(profiles[1].name, "beta");
        assert_eq!(profiles[2].name, "gamma");
    }

    /// A global profile exactly as the pre-nested build wrote it.
    const LEGACY_GLOBAL_PROFILE: &str = r#"id = "550e8400-e29b-41d4-a716-446655440000"
name = "prod-db-tunnel"
host = "bastion.example.com"
port = 2222
user = "deploy"
identity_file = "/home/deploy/.ssh/id_ed25519"
forwards = []
auto_connect = true

[options]
server_alive_interval = 30
server_alive_count_max = 5
strict_host_key_checking = "AcceptNew"
compression = false
"#;

    #[test]
    fn legacy_global_profiles_are_migrated_once_with_a_backup() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);
        let dir = app.join("tunnels");
        std::fs::create_dir_all(&dir).unwrap();
        let legacy_path = dir.join("550e8400-e29b-41d4-a716-446655440000.toml");
        std::fs::write(&legacy_path, LEGACY_GLOBAL_PROFILE).unwrap();
        let nested = make_profile("already-nested");
        ProfileStore::save(&app, &nested).unwrap();
        let nested_path = dir.join(format!("{}.toml", nested.id));
        let nested_bytes = std::fs::read(&nested_path).unwrap();
        let before = ProfileStore::load_all(&app, None).unwrap();

        let backups = ProfileStore::migrate_legacy_global_profiles(&app).unwrap();

        assert_eq!(backups.len(), 1, "only the flat profile is rewritten");
        assert_eq!(
            std::fs::read_to_string(&backups[0]).unwrap(),
            LEGACY_GLOBAL_PROFILE
        );
        assert_eq!(std::fs::read(&nested_path).unwrap(), nested_bytes);
        let rewritten = std::fs::read_to_string(&legacy_path).unwrap();
        assert!(
            rewritten.contains("[ssh]") && !rewritten.contains("[options]"),
            "{rewritten}"
        );

        // The backup is not a `*.toml`, so it never loads as a second profile,
        // and the migrated profile loads as exactly what the flat one did.
        let mut after = ProfileStore::load_all(&app, None).unwrap();
        let mut before = before;
        after.sort_by(|a, b| a.id.cmp(&b.id));
        before.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(
            serde_json::to_value(&before).unwrap(),
            serde_json::to_value(&after).unwrap()
        );
        let migrated = after.iter().find(|p| p.name == "prod-db-tunnel").unwrap();
        assert_eq!(migrated.ssh.port, 2222);
        assert_eq!(migrated.ssh.server_alive_interval, 30);
        assert!(!migrated.ssh.compression);
        assert!(migrated.auto_connect);

        assert_eq!(
            ProfileStore::migrate_legacy_global_profiles(&app).unwrap(),
            [] as [std::path::PathBuf; 0]
        );
        assert_eq!(std::fs::read_to_string(&legacy_path).unwrap(), rewritten);
    }

    #[test]
    fn a_profile_that_would_not_load_after_migration_is_left_alone() {
        let tmp = TempDir::new().unwrap();
        let app = app_data(&tmp);
        let dir = app.join("tunnels");
        std::fs::create_dir_all(&dir).unwrap();
        let broken = LEGACY_GLOBAL_PROFILE.replace("port = 2222", "port = \"not-a-port\"");
        let path = dir.join("broken.toml");
        std::fs::write(&path, &broken).unwrap();

        let err = ProfileStore::migrate_legacy_global_profiles(&app).unwrap_err();

        assert!(err.to_string().contains("left unmigrated"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no backup for a skipped file"
        );
    }

    #[test]
    fn migrating_without_a_tunnels_dir_is_a_no_op() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(
            ProfileStore::migrate_legacy_global_profiles(&app_data(&tmp)).unwrap(),
            [] as [std::path::PathBuf; 0]
        );
    }
}
