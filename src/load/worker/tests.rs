use super::*;

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

#[test]
fn a_worker_of_another_protocol_is_refused() {
    for line in ["2", "01", "+1", "", "2 10 100"] {
        let refused = arguments(&words(line)).unwrap_err();
        let first = line.split(' ').next().unwrap();
        let said = format!("speaks protocol {PROTOCOL}, not \"{first}\"");
        assert!(refused.contains(&said), "{refused}");
    }
    assert!(arguments(&[]).is_err());
}

#[test]
fn the_limits_not_given_are_the_defaults() {
    let limits = |cpu, heap| Ok(Limits { cpu, heap });
    assert_eq!(arguments(&words("1")), limits(limits::CPU, limits::HEAP));
    assert_eq!(arguments(&words("1 3")), limits(3, limits::HEAP));
    assert_eq!(arguments(&words("1 3 1048576")), limits(3, 1 << 20));
}

#[test]
fn limits_that_are_not_numbers_are_refused() {
    for line in ["1 0", "1 x", "1 -1", "1 3 0", "1 3 1k", "1 3 4 5"] {
        assert!(arguments(&words(line)).is_err(), "{line}");
    }
}
