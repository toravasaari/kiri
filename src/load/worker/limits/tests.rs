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
    setrlimit(Resource::Cpu, before.clone()).unwrap();
    let soft = armed.current.unwrap();
    let lowest = soft_cpu(start, budget, before.maximum);
    let highest = soft_cpu(end, budget, before.maximum);
    assert!(
        (lowest..=highest).contains(&soft),
        "{soft} not in {lowest}..={highest}"
    );
    assert_eq!(armed.maximum, before.maximum);
}

/// Turns core files off for this test's process, which keeps it so; a test
/// that crashes then leaves no core file either.
#[test]
fn core_files_are_turned_off_for_good() {
    no_core().unwrap();
    let core = getrlimit(Resource::Core);
    assert_eq!((core.current, core.maximum), (Some(0), Some(0)));
}
