//! Each rule refuses what it guards and passes neutral text, so a broken pattern cannot pass the
//! tree silently.
use crate::pins::SdkPin;
use crate::rules::{self, Scope, insensitive, lines};
use crate::toml_scan::offending_tables;

type Outcome = Result<(), String>;

fn expect(pattern: &str, refused: &str, passing: &str) -> Outcome {
    let pattern = insensitive(pattern).map_err(|e| e.to_string())?;
    assert!(pattern.is_match(refused), "pattern misses: {refused}");
    assert!(!pattern.is_match(passing), "pattern overreaches: {passing}");
    Ok(())
}

#[test]
fn compile_time_and_build_script_reads_are_refused() -> Outcome {
    expect(
        rules::COMPILED_IN,
        r#"const T: &str = env!("FLANFORGE__WEBUI__RUM__CLIENT_TOKEN");"#,
        r#"env!("CARGO_PKG_VERSION"); // FLANFORGE_INSTRUMENT"#,
    )?;
    expect(
        rules::WORD,
        r#"println!("cargo:rerun-if-env-changed=FLANFORGE__WEBUI__RUM__SITE");"#,
        r#"println!("cargo:rerun-if-changed=instrument");"#,
    )?;
    // Case-insensitive letters stay letters: INSTRUMENT holds no RUM word.
    expect(rules::WORD, "RUM_SITE", "INSTRUMENT")
}

#[test]
fn build_flags_and_features_are_refused() -> Outcome {
    expect(
        rules::DOCKER_ARG,
        "ARG FLANFORGE__WEBUI__RUM__ENABLED=true",
        "ENV FLANFORGE__SERVER__LISTEN=0.0.0.0:8080",
    )?;
    expect(
        &rules::cfg_flag(),
        r#"RUSTFLAGS="--cfg rum_enabled""#,
        r#"RUSTFLAGS="--cfg tokio_unstable""#,
    )?;
    expect(rules::FEATURE, "rum = []", "instrument = []")
}

#[test]
fn shipped_environment_values_are_refused() -> Outcome {
    let on = rules::env_on();
    expect(
        &on,
        "- FLANFORGE__WEBUI__RUM__ENABLED=true",
        "- FLANFORGE__WEBUI__RUM__ENABLED=false",
    )?;
    expect(
        &on,
        r#"export FLANFORGE__WEBUI__RUM__ENABLED := "true""#,
        r#"FLANFORGE__WEBUI__RUM__ENABLED: "false" # off"#,
    )?;
    expect(
        &on,
        "FLANFORGE__WEBUI__RUM__ENABLED: ${{ vars.RUM }}",
        "FLANFORGE__WEBUI__RUM__ENABLED: false",
    )?;
    expect(
        &rules::env_value(),
        "FLANFORGE__WEBUI__RUM__SITE: rum.example",
        "FLANFORGE__WEBUI__RUM__SITE: ${FLANFORGE__WEBUI__RUM__SITE:-}",
    )
}

#[test]
fn shipped_overrides_are_refused() -> Outcome {
    expect(
        &rules::set_on(),
        "flanforged daemon run --set webui.rum.enabled=true",
        "--set webui.rum.enabled=false",
    )?;
    expect(
        &rules::set_value(),
        "--set webui.rum.site=rum.example",
        "--set webui.rum.site=",
    )
}

#[test]
fn dockerfile_continuations_join_before_matching() -> Outcome {
    let joined = lines(
        Scope::Dockerfiles,
        "ENV A=1 \\\n    FLANFORGE__WEBUI__RUM__ENV=production\nRUN true\n",
    );
    let pattern = insensitive(rules::DOCKER_ARG).map_err(|e| e.to_string())?;
    assert_eq!(joined.len(), 2, "{joined:?}");
    assert!(
        pattern.is_match(&joined[0]),
        "the Dockerfile check misses a continued ENV"
    );
    assert!(!pattern.is_match(&joined[1]));
    Ok(())
}

#[test]
fn scopes_follow_the_pathspecs() {
    assert!(Scope::Shipped.is_covering("config.libvirt.example.toml"));
    assert!(Scope::Shipped.is_covering("deploy/compose.prod.yaml"));
    assert!(!Scope::Shipped.is_covering("crates/flanforge/src/main.rs"));
    assert!(Scope::BuildScripts.is_covering("crates/webui-routes/build.rs"));
    assert!(Scope::CfgCarriers.is_covering(".cargo/config.toml"));
    assert!(!Scope::CfgCarriers.is_covering("Cargo.toml"));
}

#[test]
fn the_toml_check_refuses_every_on_spelling() {
    for on in [
        "[webui.rum]\nenabled = true\n",
        "[webui]\nrum.enabled = true\n",
        "[webui]\nrum = { enabled = true }\n",
        "webui.rum.site = \"rum.example\"\n",
        "[ webui . \"rum\" ]\n\"client_token\" = 't'\n",
        "webui = { rum = { enabled = true } }\n",
    ] {
        assert_ne!(
            offending_tables(on),
            Ok(vec![]),
            "the TOML check misses: {on}"
        );
    }
    assert!(offending_tables("[webui.rum]\nenabled = tru\n").is_err());
    let neutral = "[webui.rum]\n# enabled = true\nenabled = false\nsite = \"\"\n[server]\nsite = \"x\"\n\
                   [drum]\nenabled = true\n";
    assert_eq!(offending_tables(neutral), Ok(vec![]));
}

#[test]
fn bundle_pins_name_the_same_bytes_at_the_served_paths() -> Outcome {
    let local = SdkPin::local(
        "package = \"@o/rum\"\nversion = \"1.2.3\"\ntarball_sha256 = \"aa\"\nbundle_sha256 = \"bb\"\nlicense_sha256 = \"cc\"\n",
    )?;
    let spec = |bundle: &str| {
        format!(
            "[[packages]]\npackage = \"@o/rum\"\nversion = \"1.2.3\"\ntarball_sha256 = \"sha256:aa\"\n\
             files = {{ \"bundle/openobserve-rum.js\" = {{ destination = \"{bundle}\", sha256 = \"sha256:bb\" }}, \
             \"LICENSE\" = {{ destination = \"vendor/openobserve-rum-LICENSE\", sha256 = \"sha256:cc\" }} }}\n"
        )
    };
    assert_eq!(
        SdkPin::bundled(&spec("vendor/openobserve-rum.js"), "@o/rum"),
        Ok(local)
    );
    assert!(SdkPin::bundled(&spec("rum.js"), "@o/rum").is_err());
    assert!(SdkPin::bundled(&spec("vendor/openobserve-rum.js"), "@o/other").is_err());
    Ok(())
}
