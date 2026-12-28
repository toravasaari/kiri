use super::*;

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn the_cpu_limit_is_the_time_used_rounded_up_and_the_budget() {
    assert_eq!(soft_cpu(Duration::ZERO, 10, None), 10);
    assert_eq!(soft_cpu(Duration::from_millis(1), 10, None), 11);
    assert_eq!(soft_cpu(SECOND * 2, 10, None), 12);
    assert_eq!(soft_cpu(Duration::from_millis(2001), 1, None), 4);
}

#[test]
fn the_cpu_limit_stays_within_the_hard_limit() {
    assert_eq!(soft_cpu(SECOND * 3, 10, Some(8)), 8);
    assert_eq!(soft_cpu(SECOND * 3, 10, Some(20)), 13);
    assert_eq!(soft_cpu(Duration::MAX, u64::MAX, None), u64::MAX);
}

/// Arms the CPU limit of this test's process with a budget it cannot
/// reach, and sets it back.
#[test]
fn arming_the_cpu_limit_sets_only_the_soft_limit() {
    let before = getrlimit(Resource::Cpu);
    let used = || {
        let used = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
        Duration::new(used.tv_sec as u64, used.tv_nsec as u32)
    };
    let budget = 1_000_000;
    let start = used();
    arm_cpu(budget).unwrap();
    let end = used();
    let armed = getrlimit(Resource::Cpu);
    setrlimit(Resource::Cpu, before).unwrap();
    let soft = armed.current.unwrap();
    let lowest = soft_cpu(start, budget, before.maximum);
    let highest = soft_cpu(end, budget, before.maximum);
    assert!(
        (lowest..=highest).contains(&soft),
        "{soft} not in {lowest}..={highest}"
    );
    assert_eq!(armed.maximum, before.maximum);
}

#[test]
fn the_core_limit_is_never_above_the_hard_limit() {
    let most = if cfg!(target_os = "linux") { 1 } else { 0 };
    assert_eq!(core_limit(None), most);
    assert_eq!(core_limit(Some(4096)), most);
    assert_eq!(core_limit(Some(1)), most);
    assert_eq!(core_limit(Some(0)), 0);
}

/// Turns core files off for this test's process, which keeps it so; a test
/// that crashes then leaves no core file either.
#[test]
fn core_files_are_turned_off_for_good() {
    let most = Some(core_limit(getrlimit(Resource::Core).maximum));
    no_core().unwrap();
    let core = getrlimit(Resource::Core);
    assert_eq!((core.current, core.maximum), (most, most));
}

/// A program started after [`no_core`] ends by its signal without a core
/// dump, also where the system pipes the dumps to a program.
#[cfg(target_os = "linux")]
#[test]
fn a_crash_makes_no_core_dump() {
    use std::os::unix::process::ExitStatusExt;

    if getrlimit(Resource::Core).maximum == Some(0) {
        return; // The limit cannot be raised to the one byte that is needed.
    }
    no_core().unwrap();
    let crashed = std::process::Command::new("sh")
        .args(["-c", "kill -SEGV $$"])
        .status()
        .unwrap();
    assert_eq!(crashed.signal(), Some(11));
    assert!(!crashed.core_dumped(), "{crashed:?}");
}
