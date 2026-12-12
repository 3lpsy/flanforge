use super::*;

#[test]
fn override_arguments_validate_structure_without_interpreting_values() {
    let parsed = "runtime.backend.qemu_img_path=/opt/bin/qemu-img"
        .parse::<ConfigOverrideArgument>()
        .unwrap_or_else(|error| unreachable!("valid override: {error}"));
    assert_eq!(parsed.key(), "runtime.backend.qemu_img_path");
    assert_eq!(parsed.value(), "/opt/bin/qemu-img");

    for rejected in [
        "runtime.backend.kind",
        "runtime..kind=libvirt",
        "runtime.backend.kind=libvirt\nother",
    ] {
        assert!(
            rejected.parse::<ConfigOverrideArgument>().is_err(),
            "{rejected}"
        );
    }
    let empty = "tailscale.extra_args="
        .parse::<ConfigOverrideArgument>()
        .unwrap_or_else(|error| unreachable!("empty string override: {error}"));
    assert_eq!(empty.value(), "");
}
