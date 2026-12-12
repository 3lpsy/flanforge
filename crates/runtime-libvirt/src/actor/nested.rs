use crate::RuntimeError;

/// Selects the host's nested CPU feature; libvirt verifies it at domain start.
pub(super) fn cpu_feature(capabilities: &str) -> Result<&'static str, RuntimeError> {
    let document = roxmltree::Document::parse(capabilities)
        .map_err(|_| RuntimeError::manifest("invalid host CPU capabilities"))?;
    let cpu = document
        .root_element()
        .children()
        .find(|node| node.has_tag_name("host"))
        .and_then(|host| host.children().find(|node| node.has_tag_name("cpu")))
        .ok_or_else(|| RuntimeError::manifest("host CPU capabilities are missing"))?;
    let vendor = cpu
        .children()
        .find(|node| node.has_tag_name("vendor"))
        .and_then(|node| node.text());
    match vendor {
        Some("Intel") => Ok("vmx"),
        Some("AMD") => Ok("svm"),
        _ => Err(RuntimeError::manifest(
            "nested virtualization requires an Intel or AMD host CPU",
        )),
    }
}

#[cfg(test)]
mod tests;
