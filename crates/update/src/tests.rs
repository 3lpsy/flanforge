use base64::{Engine, engine::general_purpose::STANDARD};
use ring::signature::{Ed25519KeyPair, KeyPair};

use super::*;

const REPOSITORY: &str = "owner/flanforge";
const ASSET: &str = "flanforged-linux-x86_64";
const SUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn signer() -> Result<(Ed25519KeyPair, String), Box<dyn std::error::Error>> {
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "keygen")?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "key")?;
    let public = STANDARD.encode(pair.public_key().as_ref());
    Ok((pair, public))
}

#[test]
fn pinned_key_is_an_ed25519_spki_pem() -> Result<(), ReleaseError> {
    public_key(DEFAULT_PUBLIC_KEY)?;
    assert!(fingerprint(DEFAULT_PUBLIC_KEY)?.starts_with("SHA256:"));
    Ok(())
}

#[test]
fn statement_matches_forge_ci_bytes() -> Result<(), ReleaseError> {
    let expected = format!(
        "forge-ci-artifact-v1\0{{\"repository\":\"{REPOSITORY}\",\"kind\":\"file\",\"name\":\"{ASSET}\",\"version\":\"1.2.3\",\"sha256\":\"{SUM}\"}}"
    );
    assert_eq!(
        statement(REPOSITORY, ASSET, "1.2.3", SUM)?,
        expected.into_bytes()
    );
    Ok(())
}

#[test]
fn signature_binds_every_statement_field() -> Result<(), Box<dyn std::error::Error>> {
    let (pair, key) = signer()?;
    let signature = pair.sign(&statement(REPOSITORY, ASSET, "1.2.3", SUM)?);
    verify_artifact(&key, REPOSITORY, ASSET, "1.2.3", SUM, signature.as_ref())?;
    let other_sum = SUM.replace('0', "1");
    for (repository, name, version, sum) in [
        ("owner/other", ASSET, "1.2.3", SUM),
        (REPOSITORY, "flanforged-darwin-arm64", "1.2.3", SUM),
        (REPOSITORY, ASSET, "1.2.4", SUM),
        (REPOSITORY, ASSET, "1.2.3", other_sum.as_str()),
    ] {
        assert_eq!(
            verify_artifact(&key, repository, name, version, sum, signature.as_ref()),
            Err(ReleaseError::Rejected("release signature does not verify"))
        );
    }
    let (_, stranger) = signer()?;
    assert!(
        verify_artifact(
            &stranger,
            REPOSITORY,
            ASSET,
            "1.2.3",
            SUM,
            signature.as_ref()
        )
        .is_err()
    );
    assert!(verify_artifact(&key, REPOSITORY, ASSET, "1.2.3", SUM, &[0; 63]).is_err());
    Ok(())
}

#[test]
fn versions_are_exact_and_numeric() -> Result<(), ReleaseError> {
    assert!(Version::parse("0.10.0")? > Version::parse("0.9.12")?);
    assert_eq!(Version::parse("1.2.3")?.to_string(), "1.2.3");
    for bad in [
        "1.2",
        "1.2.3.4",
        "01.2.3",
        "1.2.3-rc1",
        "v1.2.3",
        "1..3",
        " 1.2.3",
        "1.2.x",
    ] {
        assert!(ensure_release_version(bad).is_err(), "{bad}");
    }
    Ok(())
}

#[test]
fn checksum_file_names_exactly_this_asset() -> Result<(), ReleaseError> {
    assert_eq!(
        checksum_from_file(&format!("{SUM}  {ASSET}\n"), ASSET)?,
        SUM
    );
    assert_eq!(checksum_from_file(&format!("{SUM} *{ASSET}"), ASSET)?, SUM);
    assert!(checksum_from_file(&format!("{SUM}  other\n"), ASSET).is_err());
    assert!(checksum_from_file(&format!("{SUM}  {ASSET}\n{SUM}  {ASSET}\n"), ASSET).is_err());
    assert!(checksum_from_file(&format!("{}  {ASSET}", SUM.to_uppercase()), ASSET).is_err());
    Ok(())
}

#[test]
fn release_urls_are_plain_https() -> Result<(), ReleaseError> {
    let template = "https://forge.example/o/r/releases/download/v{version}/{artifact}";
    assert_eq!(
        artifact_url(template, "1.2.3", ASSET)?.as_str(),
        "https://forge.example/o/r/releases/download/v1.2.3/flanforged-linux-x86_64"
    );
    assert!(artifact_url("http://forge.example/{version}/{artifact}", "1.2.3", ASSET).is_err());
    assert!(
        artifact_url(
            "https://u:p@forge.example/{version}/{artifact}",
            "1.2.3",
            ASSET
        )
        .is_err()
    );
    assert!(
        artifact_url(
            "https://forge.example/{version}/{artifact}/{x}",
            "1.2.3",
            ASSET
        )
        .is_err()
    );
    assert!(artifact_url("https://forge.example/{artifact}", "1.2.3", ASSET).is_err());
    assert!(artifact_url(template, "../1", ASSET).is_err());
    Ok(())
}

#[test]
fn repositories_are_owner_and_name() {
    assert!(ensure_repository("owner/flanforge").is_ok());
    for bad in ["flanforge", "a/b/c", "../x", "a/", "a/b c", "-a/b"] {
        assert!(ensure_repository(bad).is_err(), "{bad}");
    }
}
