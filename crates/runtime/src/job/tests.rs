use flanforge_core::{Allocation, AllocationMode};
use flanforge_identifiers::VmName;

#[test]
fn job_binding_uses_the_durable_selection_and_preserves_legacy_defaults() {
    let profile = flanforge_test_support::profile();
    let mut allocation = Allocation::new(
        flanforge_test_support::request(),
        VmName::new("ci-job").unwrap_or_else(|error| unreachable!("fixture: {error}")),
        profile.runner_label.clone(),
        AllocationMode::Cold,
        flanforge_test_support::size(),
    );
    assert_eq!(
        super::job_binding(&allocation, &profile).job_name,
        profile.job_name
    );
    allocation.request.job_name = Some("test-crates".into());
    let binding = super::job_binding(&allocation, &profile);
    assert_eq!(binding.job_name, "test-crates");
    assert_eq!(binding.run_id, allocation.request.run_id);
    assert_eq!(binding.label, allocation.runner_label.as_str());
}
