use flanforge_identifiers::VmName;

use super::HotPool;

fn vm_name() -> VmName {
    VmName::new("ci-hot-project-0123456789ab")
        .unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

/// A long-lived child stands in for `tart run`: holding the handle is what
/// keeps the VM alive, so the handle is the whole of what the pool owns.
fn guest_process() -> tokio::process::Child {
    tokio::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("sleep 30")
        .kill_on_drop(true)
        .spawn()
        .unwrap_or_else(|error| unreachable!("fixture: {error}"))
}

/// The pool's hold is what makes cleanup decidable: a guest it declined is
/// dropped rather than left running with nothing supervising it, and one it
/// claimed is not cleanup's to drop.
#[tokio::test]
async fn a_guest_the_pool_declined_is_dropped_and_a_claimed_one_is_kept() {
    let pool = HotPool::default();
    let name = vm_name();

    pool.park(&name, guest_process()).await;
    assert!(!pool.is_claimed(&name).await);
    assert!(pool.release_unclaimed(&name).await);
    assert!(!pool.release(&name).await, "the declined guest was kept");

    pool.park(&name, guest_process()).await;
    assert!(pool.claim(&name).await);
    assert!(
        !pool.release_unclaimed(&name).await,
        "cleanup dropped a guest the pool had claimed"
    );
    assert!(pool.is_holding(&name).await);
    assert!(pool.release(&name).await);
    assert!(!pool.is_holding(&name).await);
}

/// Nothing parked it means the machine is not this daemon's to keep, which
/// is what a restart leaves behind.
#[tokio::test]
async fn an_unparked_machine_cannot_be_claimed() {
    let pool = HotPool::default();
    assert!(!pool.claim(&vm_name()).await);
    assert!(!pool.is_holding(&vm_name()).await);
}

/// A child that already exited is a machine that is already gone, whatever
/// the record says, so the liveness probe must not answer from the claim.
#[tokio::test]
async fn a_claimed_guest_whose_process_exited_is_not_held() {
    let pool = HotPool::default();
    let name = vm_name();
    let mut exited = guest_process();
    exited
        .kill()
        .await
        .unwrap_or_else(|error| unreachable!("fixture: {error}"));

    pool.park(&name, exited).await;
    assert!(pool.claim(&name).await);
    assert!(
        !pool.is_holding(&name).await,
        "a dead process still read as a live machine"
    );
}
