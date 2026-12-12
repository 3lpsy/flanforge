use roxmltree::Document;
use virt::domain::Domain;

use crate::RuntimeError;

use super::MAX_XML_BYTES;

#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct DomainDisks {
    pub(super) paths: Vec<String>,
    pub(super) volumes: Vec<(String, String)>,
}

pub(super) fn domain_disks(domain: &Domain) -> Result<DomainDisks, RuntimeError> {
    let is_persistent = domain
        .is_persistent()
        .map_err(|error| RuntimeError::libvirt("retirement domain persistence", error))?;
    read_domain_disks(is_persistent, |flags| {
        domain
            .get_xml_desc(flags)
            .map_err(|error| RuntimeError::libvirt("retirement domain XML", error))
    })
}

/// A running domain can have different disks configured for its next boot.
pub(super) fn read_domain_disks(
    is_persistent: bool,
    mut read: impl FnMut(u32) -> Result<String, RuntimeError>,
) -> Result<DomainDisks, RuntimeError> {
    let mut disks = parse_domain_disks(&read(0)?)?;
    if is_persistent {
        let persistent = parse_domain_disks(&read(virt::sys::VIR_DOMAIN_XML_INACTIVE)?)?;
        disks.paths.extend(persistent.paths);
        disks.volumes.extend(persistent.volumes);
        disks.paths.sort();
        disks.paths.dedup();
        disks.volumes.sort();
        disks.volumes.dedup();
    }
    Ok(disks)
}

/// Direct disk attachments and every declared backing layer remain references.
pub(super) fn parse_domain_disks(xml: &str) -> Result<DomainDisks, RuntimeError> {
    if xml.len() > MAX_XML_BYTES {
        return Err(RuntimeError::ownership("domain XML is oversized"));
    }
    let document = Document::parse(xml).map_err(RuntimeError::ownership)?;
    let mut disks = DomainDisks::default();
    for node in document.descendants().filter(|node| {
        node.has_tag_name("source") && node.ancestors().any(|parent| parent.has_tag_name("disk"))
    }) {
        if let Some(path) = node.attribute("file").or_else(|| node.attribute("dev")) {
            disks.paths.push(path.to_owned());
        }
        if let (Some(pool), Some(volume)) = (node.attribute("pool"), node.attribute("volume")) {
            disks.volumes.push((pool.to_owned(), volume.to_owned()));
        }
    }
    Ok(disks)
}
