//! Every build ships RUM off: the contract files keep their pins, the SDK bundle is never tracked,
//! no build input names or enables RUM and both bundle builds pin one SDK. forge-ci's mirror refuses
//! a deployment's settings.
use crate::{
    pins::{self, SdkPin},
    rules::{self, lines},
    toml_scan::{is_scanned_toml, offending_tables},
    tree::Tree,
};

type Outcome = Result<(), String>;

fn tree() -> Result<Tree, String> {
    Tree::workspace().map_err(|e| format!("the workspace tree is unreadable: {e}"))
}

fn text(tree: &Tree, path: &str) -> Result<String, String> {
    let bytes = tree.read(path).map_err(|e| format!("{path}: {e}"))?;
    String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8"))
}

#[test]
fn contract_files_keep_their_pins() -> Outcome {
    let changed = pins::changed_contract_files(&tree()?).map_err(|e| e.to_string())?;
    assert!(
        changed.is_empty(),
        "RUM contract files changed; review and re-pin: {changed:?}"
    );
    Ok(())
}

#[test]
fn the_sdk_bundle_is_never_tracked() -> Outcome {
    let found = pins::tracked_bundles(&tree()?).map_err(|e| e.to_string())?;
    assert!(found.is_empty(), "the SDK bundle is tracked: {found:?}");
    Ok(())
}

#[test]
fn no_build_input_compiles_in_enables_or_carries_rum() -> Outcome {
    let tree = tree()?;
    let mut refused = Vec::new();
    for rule in rules::rules().map_err(|e| e.to_string())? {
        for path in tree
            .files()
            .iter()
            .filter(|path| rule.scope.is_covering(path))
        {
            let Some(content) = tree.text(path).map_err(|e| format!("{path}: {e}"))? else {
                continue;
            };
            for (number, line) in lines(rule.scope, &content).iter().enumerate() {
                if rule.is_refused(line) {
                    refused.push(format!("{path}:{}: {}", number + 1, rule.why));
                }
            }
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
    Ok(())
}

#[test]
fn tracked_toml_keeps_rum_off() -> Outcome {
    let tree = tree()?;
    let mut refused = Vec::new();
    for path in tree.files().iter().filter(|path| is_scanned_toml(path)) {
        match offending_tables(&text(&tree, path)?) {
            Ok(tables) => refused.extend(
                tables
                    .into_iter()
                    .map(|t| format!("{path}: [{t}] turns RUM on or carries a value")),
            ),
            Err(error) => refused.push(format!("{path}: {error}")),
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
    Ok(())
}

#[test]
fn local_and_forge_ci_bundles_pin_the_same_sdk() -> Outcome {
    let tree = tree()?;
    let local = SdkPin::local(&text(&tree, pins::SDK_PIN)?)?;
    // The GitHub snapshot has no Forge CI bundle to compare with the local pin.
    let has = |path: &str| tree.files().iter().any(|file| file == path);
    if has(".github/workflows/build.yml") && !has(".forgejo/ci.toml") {
        return Ok(());
    }
    let bundled = SdkPin::bundled(&text(&tree, pins::BUNDLE_SPEC)?, &local.package)?;
    assert_eq!(
        local,
        bundled,
        "{} and {} pin different SDK bytes",
        pins::SDK_PIN,
        pins::BUNDLE_SPEC
    );
    Ok(())
}
