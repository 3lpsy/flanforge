use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use flanforge_identifiers::ProfileName;

use super::*;
use crate::{
    ConfigDocument, ConfigEditError, ConfigLoadError, EditValue, EditableDocument, LiveFile,
};

const MANAGED: &str = "[managed]\nmode = \"managed\"\n";

/// A profile table that validates beside the starter's `liftfg`.
fn profile(name: &str, label: &str, cpu_count: u8) -> String {
    format!(
        "[profiles.{name}]\nrepository = \"owner/{name}\"\ntemplate = \"flanforge-base\"\n\
         runner_label = \"{label}\"\njob_name = \"build\"\nallowed_workflows = [\"ci.yml\"]\n\
         allowed_events = [\"push\"]\nallowed_refs = [\"refs/heads/main\"]\ncpu_count = {cpu_count}\n\
         memory_mb = 8192\nboot_timeout_seconds = 300\nidle_timeout_seconds = 600\n\
         job_timeout_seconds = 3600\ncleanup_timeout_seconds = 120\n"
    )
}

fn managed(text: &str) -> ManagedConfig {
    ManagedConfig::parse(&[("managed.toml".to_owned(), text.to_owned())])
        .unwrap_or_else(|error| unreachable!("managed fixture: {error}"))
}

/// The starter (UI profile `liftfg`) plus a second web UI profile `ui-only`.
fn live(directory: &Path) -> PathBuf {
    let path = directory.join("config.toml");
    let text = format!(
        "{}\n{}",
        crate::STARTER_CONFIG,
        profile("ui-only", "ui-only", 2)
    );
    std::fs::write(&path, text).unwrap_or_else(|error| unreachable!("live fixture: {error}"));
    path
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| unreachable!("read: {error}"))
}

async fn raw(path: &Path) -> toml::Table {
    ConfigDocument::open(path)
        .await
        .unwrap_or_else(|error| unreachable!("open: {error}"))
        .raw()
        .as_table()
        .cloned()
        .unwrap_or_default()
}

fn lines(plan: &Plan) -> Vec<String> {
    plan.changes().iter().flat_map(Change::lines).collect()
}

fn none() -> BTreeSet<ProfileName> {
    BTreeSet::new()
}

#[test]
fn fragments_merge_but_a_key_or_a_profile_defined_twice_is_refused() {
    let files = |second: &str| {
        ManagedConfig::parse(&[
            (
                "a.toml".to_owned(),
                format!(
                    "{MANAGED}[server]\nlisten = \"127.0.0.1:1\"\n{}",
                    profile("one", "one", 2)
                ),
            ),
            ("b.toml".to_owned(), second.to_owned()),
        ])
    };
    let merged = files("[server]\nshutdown_grace_seconds = 9\n")
        .unwrap_or_else(|error| unreachable!("merge: {error}"));
    let keys: Vec<String> = merged.settings().into_iter().map(|(key, _)| key).collect();
    assert_eq!(keys, ["server.listen", "server.shutdown_grace_seconds"]);
    assert_eq!(merged.profile_names(), ["one"]);
    assert!(matches!(
        files("[server]\nlisten = \"127.0.0.1:2\"\n"),
        Err(ManagedConfigError::Duplicate { key }) if key == "server.listen"
    ));
    assert!(matches!(
        files("[profiles.one]\ncpu_count = 4\n"),
        Err(ManagedConfigError::Duplicate { key }) if key == "profiles.one"
    ));
}

#[test]
fn a_mode_is_required_and_reserved_tables_are_refused() {
    let parse = |text: &str| ManagedConfig::parse(&[("m.toml".to_owned(), text.to_owned())]);
    assert!(matches!(
        parse("[server]\nlisten = \"127.0.0.1:1\"\n"),
        Err(ManagedConfigError::Mode)
    ));
    assert!(matches!(
        parse("[managed]\nmode = \"seed\"\n"),
        Err(ManagedConfigError::Mode)
    ));
    assert!(matches!(
        parse("[managed]\nmode = \"plan\"\nextra = 1\n"),
        Err(ManagedConfigError::Reserved { .. })
    ));
    assert!(matches!(
        parse(&format!("{MANAGED}[config_owned]\nprofiles = []\n")),
        Err(ManagedConfigError::Reserved { .. })
    ));
    assert!(matches!(
        parse("not toml ="),
        Err(ManagedConfigError::Toml { .. })
    ));
    assert_eq!(
        parse(MANAGED).map(|config| config.mode()).ok(),
        Some(ManagedMode::Managed)
    );
}

#[tokio::test]
async fn plan_mode_reports_every_change_field_by_field_and_writes_nothing() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let before = read(&path);
    let adopted = crate::STARTER_CONFIG
        .split("[profiles.liftfg]")
        .nth(1)
        .unwrap_or_default()
        .replacen("cpu_count = 4", "cpu_count = 6", 1);
    let source = managed(&format!(
        "[managed]\nmode = \"plan\"\n[server]\nallocation_wait_seconds = 900\nshutdown_grace_seconds = 30\n\
         [profiles.liftfg]{adopted}\n{}",
        profile("halogen", "halogen", 4)
    ));

    let plan = plan_managed(&path, &source, &none())
        .await
        .unwrap_or_else(|error| unreachable!("plan: {error}"));
    let lines = lines(&plan);

    assert!(lines.contains(&"setting server.allocation_wait_seconds: 600 -> 900".to_owned()));
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("shutdown_grace_seconds"))
    );
    assert!(lines.contains(&"profile liftfg: adopted from the web UI, replaced whole".to_owned()));
    assert!(lines.contains(&"profile liftfg.cpu_count: 4 -> 6".to_owned()));
    assert!(lines.contains(&"profile halogen: created".to_owned()));
    assert!(!lines.iter().any(|line| line.contains("ui-only")));
    assert_eq!(read(&path), before);
}

#[tokio::test]
async fn managed_mode_adopts_creates_and_records_ownership_then_converges() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let liftfg = crate::STARTER_CONFIG
        .split("[profiles.liftfg]")
        .nth(1)
        .unwrap_or_default();
    let source = managed(&format!(
        "{MANAGED}[server]\nallocation_wait_seconds = 900\n[profiles.liftfg]{liftfg}\n{}",
        profile("halogen", "halogen", 4)
    ));

    let applied = apply_managed(&path, &source, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    assert!(applied.is_write_needed());
    let table = raw(&path).await;
    assert_eq!(
        table["server"]["allocation_wait_seconds"].as_integer(),
        Some(900)
    );
    assert_eq!(
        table["profiles"]["halogen"]["cpu_count"].as_integer(),
        Some(4)
    );
    let owned: flanforge_config_model::ConfigOwned = table["config_owned"]
        .clone()
        .try_into()
        .unwrap_or_else(|error| unreachable!("owned: {error}"));
    assert!(owned.is_profile_owned("liftfg") && owned.is_profile_owned("halogen"));
    assert!(!owned.is_profile_owned("ui-only"));
    assert!(owned.is_setting_owned("server.allocation_wait_seconds"));

    let again = apply_managed(&path, &source, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("reapply: {error}"));
    assert!(!again.is_write_needed());
}

#[tokio::test]
async fn a_web_ui_profile_the_managed_config_does_not_name_is_never_touched() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let ui_only = profile("ui-only", "ui-only", 2);
    let source = managed(&format!("{MANAGED}{}", profile("halogen", "halogen", 4)));
    apply_managed(&path, &source, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    // Dropping every managed profile retires only what the managed config owned.
    let emptied = managed(MANAGED);
    let plan = apply_managed(&path, &emptied, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("apply: {error}"));

    let text = read(&path);
    assert!(text.contains(&ui_only), "{text}");
    assert!(text.contains("[profiles.liftfg]"));
    assert!(
        !lines(&plan)
            .iter()
            .any(|line| line.contains("ui-only") || line.contains("liftfg"))
    );
}

#[tokio::test]
async fn a_dropped_profile_retires_first_and_leaves_only_once_drained() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let declared = managed(&format!("{MANAGED}{}", profile("halogen", "halogen", 4)));
    apply_managed(&path, &declared, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    let dropped = managed(MANAGED);
    let halogen: BTreeSet<ProfileName> =
        [ProfileName::new("halogen").unwrap_or_else(|error| unreachable!("{error}"))].into();

    let retired = apply_managed(&path, &dropped, &halogen, LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("retire: {error}"));
    assert!(matches!(retired.changes(), [Change::RetireProfile { name }] if name == "halogen"));
    assert!(retired.owned_after().is_retiring("halogen"));
    assert!(raw(&path).await["profiles"].get("halogen").is_some());

    let busy = apply_managed(&path, &dropped, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("busy: {error}"));
    assert!(!busy.is_write_needed());
    assert!(raw(&path).await["profiles"].get("halogen").is_some());

    let removed = apply_managed(&path, &dropped, &halogen, LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("remove: {error}"));
    assert!(matches!(removed.changes(), [Change::RemoveProfile { name }] if name == "halogen"));
    let table = raw(&path).await;
    assert!(table["profiles"].get("halogen").is_none());
    assert!(table.get("config_owned").is_none());
}

#[tokio::test]
async fn a_redeclared_retiring_profile_is_restored() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let declared = managed(&format!("{MANAGED}{}", profile("halogen", "halogen", 4)));
    apply_managed(&path, &declared, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    apply_managed(&path, &managed(MANAGED), &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("retire: {error}"));

    let restored = apply_managed(&path, &declared, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("restore: {error}"));
    assert!(matches!(restored.changes(), [Change::RestoreProfile { name }] if name == "halogen"));
    assert!(!restored.owned_after().is_retiring("halogen"));
}

#[tokio::test]
async fn a_result_that_does_not_validate_writes_nothing() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let before = read(&path);
    // The web UI's profile already holds this runner label.
    let clash = managed(&format!(
        "{MANAGED}[server]\nallocation_wait_seconds = 900\n{}",
        profile("halogen", "ui-only", 4)
    ));

    let error = apply_managed(&path, &clash, &none(), LiveFile::MayCreate).await;
    assert!(matches!(
        error,
        Err(ManagedConfigError::Load(ConfigLoadError::Validation(_)))
    ));
    assert_eq!(read(&path), before);
}

#[tokio::test]
async fn editors_cannot_change_what_the_managed_config_owns() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let source = managed(&format!(
        "{MANAGED}[server]\nallocation_wait_seconds = 900\n{}",
        profile("halogen", "halogen", 4)
    ));
    apply_managed(&path, &source, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("apply: {error}"));
    let edit = |key: &str, value: EditValue| {
        let path = path.clone();
        let changes = BTreeMap::from([(key.to_owned(), value)]);
        async move {
            let document = EditableDocument::open(&path)
                .await
                .unwrap_or_else(|error| unreachable!("open: {error}"));
            let version = document.version();
            document
                .apply(&version, &changes, flanforge_config_model::is_ui_editable)
                .await
        }
    };
    let is_owned_refusal = |result: Result<(), ConfigEditError>| {
        matches!(
            result,
            Err(ConfigEditError::Load(ConfigLoadError::ConfigOwned { .. }))
        )
    };

    assert!(is_owned_refusal(
        edit("server.allocation_wait_seconds", EditValue::Integer(30)).await
    ));
    assert!(is_owned_refusal(
        edit("profiles.halogen.cpu_count", EditValue::Integer(2)).await
    ));
    // What the managed config does not define stays the web UI's.
    assert!(
        edit("server.shutdown_grace_seconds", EditValue::Integer(40))
            .await
            .is_ok()
    );
    assert!(
        edit("profiles.ui-only.cpu_count", EditValue::Integer(3))
            .await
            .is_ok()
    );

    let document = EditableDocument::open(&path)
        .await
        .unwrap_or_else(|error| unreachable!("open: {error}"));
    let version = document.version();
    assert!(is_owned_refusal(
        document.remove_profile(&version, "halogen").await
    ));
    let document = EditableDocument::open(&path)
        .await
        .unwrap_or_else(|error| unreachable!("open: {error}"));
    let mut formatted = document.formatted().clone();
    formatted.remove("config_owned");
    let mut plain = ConfigDocument::open(&path)
        .await
        .unwrap_or_else(|error| unreachable!("open: {error}"));
    assert!(matches!(
        plain.save(formatted).await,
        Err(ConfigLoadError::ConfigOwned { .. })
    ));
}

#[tokio::test]
async fn released_settings_keep_their_value_and_return_to_the_web_ui() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    apply_managed(
        &path,
        &managed(&format!(
            "{MANAGED}[server]\nallocation_wait_seconds = 900\n"
        )),
        &none(),
        LiveFile::MustExist,
    )
    .await
    .unwrap_or_else(|error| unreachable!("apply: {error}"));
    let released = apply_managed(&path, &managed(MANAGED), &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("release: {error}"));

    assert!(
        matches!(released.changes(), [Change::ReleaseSetting { key }] if key == "server.allocation_wait_seconds")
    );
    let table = raw(&path).await;
    assert_eq!(
        table["server"]["allocation_wait_seconds"].as_integer(),
        Some(900)
    );
    assert!(table.get("config_owned").is_none());
}

#[tokio::test]
async fn a_missing_live_file_is_created_in_managed_mode_but_never_in_plan_mode() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = directory.path().join("config.toml");
    let whole = managed(&format!("{MANAGED}{}", crate::STARTER_CONFIG));
    let planned = managed(&format!(
        "[managed]\nmode = \"plan\"\n{}",
        crate::STARTER_CONFIG
    ));

    assert!(matches!(
        plan_managed(&path, &planned, &none()).await,
        Err(ManagedConfigError::MissingLive)
    ));
    apply_managed(&path, &whole, &none(), LiveFile::MayCreate)
        .await
        .unwrap_or_else(|error| unreachable!("create: {error}"));
    crate::load_config(&path)
        .await
        .unwrap_or_else(|error| unreachable!("load: {error}"));
    let again = plan_managed(&path, &whole, &none())
        .await
        .unwrap_or_else(|error| unreachable!("plan: {error}"));
    assert!(!again.is_write_needed());
}

#[cfg(unix)]
#[tokio::test]
async fn a_configmap_directory_reads_through_its_symlinks_and_skips_hidden_entries() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let mount = directory.path().join("managed");
    let generation = mount.join("..2026_11_02");
    std::fs::create_dir_all(&generation).unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(generation.join("a.toml"), MANAGED)
        .unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::write(generation.join("b.toml"), profile("halogen", "halogen", 4))
        .unwrap_or_else(|error| unreachable!("{error}"));
    std::os::unix::fs::symlink("..2026_11_02", mount.join("..data"))
        .unwrap_or_else(|error| unreachable!("{error}"));
    for name in ["a.toml", "b.toml"] {
        std::os::unix::fs::symlink(format!("..data/{name}"), mount.join(name))
            .unwrap_or_else(|error| unreachable!("{error}"));
    }

    let source = ManagedConfig::read(&mount)
        .await
        .unwrap_or_else(|error| unreachable!("read: {error}"));
    assert_eq!(source.mode(), ManagedMode::Managed);
    assert!(source.profile("halogen").is_some());
    std::fs::write(generation.join("b.toml"), profile("halogen", "halogen", 6))
        .unwrap_or_else(|error| unreachable!("{error}"));
    let changed = ManagedConfig::read(&mount)
        .await
        .unwrap_or_else(|error| unreachable!("reread: {error}"));
    assert_ne!(changed.digest(), source.digest());
}

#[test]
fn the_conventional_directory_is_used_only_when_it_exists() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let config = directory.path().join("config.toml");
    assert_eq!(managed_config_path(&config, None), None);
    std::fs::create_dir(directory.path().join("managed.d"))
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert_eq!(
        managed_config_path(&config, None),
        Some(directory.path().join("managed.d"))
    );
    let explicit = PathBuf::from("/etc/flanforge/managed");
    assert_eq!(
        managed_config_path(&config, Some(explicit.clone())),
        Some(explicit)
    );
}

/// Plan mode says when managed mode would refuse the result, here because a
/// web UI profile already holds the label a managed profile asks for.
#[tokio::test]
async fn plan_mode_reports_what_managed_mode_would_refuse() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let clash = managed(&format!(
        "[managed]\nmode = \"plan\"\n{}",
        profile("halogen", "ui-only", 4)
    ));
    let plan = plan_managed(&path, &clash, &none())
        .await
        .unwrap_or_else(|error| unreachable!("plan: {error}"));
    assert!(
        plan.refusal()
            .is_some_and(|reason| reason.contains("runner labels")),
        "{:?}",
        plan.refusal()
    );
    let fine = managed(&format!(
        "[managed]\nmode = \"plan\"\n{}",
        profile("halogen", "halogen", 4)
    ));
    let plan = plan_managed(&path, &fine, &none())
        .await
        .unwrap_or_else(|error| unreachable!("plan: {error}"));
    assert_eq!(plan.refusal(), None);
}

/// Only a startup may create the live file; at runtime a missing file is an error.
#[tokio::test]
async fn a_live_file_missing_at_runtime_is_never_recreated() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = directory.path().join("config.toml");
    let whole = managed(&format!("{MANAGED}{}", crate::STARTER_CONFIG));
    assert!(matches!(
        apply_managed(&path, &whole, &none(), LiveFile::MustExist).await,
        Err(ManagedConfigError::MissingLive)
    ));
    assert!(!path.exists());
}

#[test]
fn non_finite_numbers_and_unaddressable_keys_are_refused() {
    let parse =
        |text: &str| ManagedConfig::parse(&[("m.toml".to_owned(), format!("{MANAGED}{text}"))]);
    assert!(matches!(
        parse("[telemetry.tracing]\nsample_rate = nan\n"),
        Err(ManagedConfigError::NotFinite { key }) if key == "telemetry.tracing.sample_rate"
    ));
    assert!(matches!(
        parse("[server]\n\"listen.port\" = 1\n"),
        Err(ManagedConfigError::Reserved { key }) if key == "server.listen.port"
    ));
}

/// An editor cannot slip past ownership with a record the guard cannot read.
#[tokio::test]
async fn a_malformed_ownership_record_refuses_every_edit() {
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let path = live(directory.path());
    let text = format!("{}\n[config_owned]\nprofiles = [\"${{P}}\"]\n", read(&path));
    std::fs::write(&path, text).unwrap_or_else(|error| unreachable!("{error}"));
    let mut document = ConfigDocument::open(&path)
        .await
        .unwrap_or_else(|error| unreachable!("open: {error}"));
    let mut formatted = document.formatted().clone();
    formatted["profiles"]["ui-only"]["cpu_count"] = toml_edit::value(3);
    assert!(matches!(
        document.save(formatted).await,
        Err(ConfigLoadError::ConfigOwned { .. })
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn fragments_outside_the_directory_or_writable_by_others_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap_or_else(|error| unreachable!("{error}"));
    let mount = directory.path().join("managed");
    std::fs::create_dir(&mount).unwrap_or_else(|error| unreachable!("{error}"));
    let outside = directory.path().join("elsewhere.toml");
    std::fs::write(&outside, MANAGED).unwrap_or_else(|error| unreachable!("{error}"));
    std::os::unix::fs::symlink(&outside, mount.join("a.toml"))
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(matches!(
        ManagedConfig::read(&mount).await,
        Err(ManagedConfigError::Outside { .. })
    ));

    std::fs::remove_file(mount.join("a.toml")).unwrap_or_else(|error| unreachable!("{error}"));
    let inside = mount.join("a.toml");
    std::fs::write(&inside, MANAGED).unwrap_or_else(|error| unreachable!("{error}"));
    std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(0o666))
        .unwrap_or_else(|error| unreachable!("{error}"));
    assert!(matches!(
        ManagedConfig::read(&mount).await,
        Err(ManagedConfigError::Writable { .. })
    ));
}
