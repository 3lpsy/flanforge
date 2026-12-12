use super::simulator_reset;
use flanforge_config_model::SimulatorReset;
use flanforge_manager::{CleanupBudget, HotReset};
use std::time::Duration;

/// One argument, so the daemon's helper allow-list stays as narrow as the
/// readiness helper's.
#[test]
fn every_reset_setting_maps_to_one_allowed_argument() {
    for (setting, argument) in [
        (SimulatorReset::None, "none"),
        (SimulatorReset::Apps, "apps"),
        (SimulatorReset::Erase, "erase"),
    ] {
        assert_eq!(
            simulator_reset(HotReset {
                simulator_reset: setting,
                budget: CleanupBudget::allow(Duration::from_mins(1)),
            }),
            argument
        );
    }
}
