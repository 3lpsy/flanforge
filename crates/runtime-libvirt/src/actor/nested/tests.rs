use super::*;

#[test]
fn nested_cpu_selection_reads_only_the_host_vendor() {
    for (vendor, feature) in [("Intel", "vmx"), ("AMD", "svm")] {
        let xml = format!(
            "<capabilities><host><cpu><vendor>{vendor}</vendor></cpu></host></capabilities>"
        );
        assert_eq!(
            cpu_feature(&xml).unwrap_or_else(|error| unreachable!("test result: {error}")),
            feature
        );
    }
    for xml in [
        "invalid",
        "<capabilities><guest><cpu><vendor>Intel</vendor></cpu></guest></capabilities>",
        "<capabilities><host><cpu><vendor>unknown</vendor></cpu></host></capabilities>",
    ] {
        assert!(cpu_feature(xml).is_err());
    }
}
