//! The `--list-` options end to end: each list in a pipe, a file and a terminal.

use std::process::Output;

use crate::common::{Scratch, command, text};

/// `kiri --list-emojis` with `args`, its output in a pipe.
fn list(args: &[&str]) -> Output {
    list_option("--list-emojis", args)
}

/// `kiri` with the list option `option` and `args`, its output in a pipe.
fn list_option(option: &str, args: &[&str]) -> Output {
    let dir = Scratch::new("list-option");
    command(&dir).arg(option).args(args).output().unwrap()
}

/// In a pipe, each emoji is a line of its own: the emoji, its shortcodes
/// and its name, separated by tabs.
#[test]
fn a_pipe_gets_one_line_per_emoji() {
    let out = list(&[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout
            .lines()
            .any(|line| line == "😄\tsmile\tgrinning face with smiling eyes"),
        "{stdout}"
    );
    assert!(stdout.lines().count() > 1000, "{stdout}");
    for line in stdout.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "{line:?}");
        assert!(fields.iter().all(|field| !field.is_empty()), "{line:?}");
    }
}

/// --list-emojis shows no file, so a file or a format is a usage error.
#[test]
fn a_file_or_a_format_is_a_usage_error() {
    for args in [&["README.md"][..], &["--format", "csv"], &["--doctor"]] {
        let out = list(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains("cannot be used with"), "{stderr}");
    }
}

/// The document a terminal gets has a table for each group. The snapshot
/// starts at the first group, leaving out the count of emoji above it,
/// which changes with the emojis crate.
#[test]
fn the_document_starts_with_the_first_group() {
    let document = kiri::list::emoji_document();
    let start: Vec<_> = document
        .lines()
        .skip_while(|line| !line.starts_with("## "))
        .take(10)
        .collect();
    insta::assert_snapshot!(start.join("\n"));
}

/// What `kiri --list-emojis` with `args` writes into a terminal until
/// `enough` says so, and kiri is killed then: reading mode takes long to
/// lay the whole list out, and the test only needs to see which mode it
/// starts in. The list is printed, not paged, so that no keys are needed.
fn in_terminal(args: &[&str], enough: impl Fn(&str) -> bool) -> String {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use std::time::Duration;

    let dir = Scratch::new("list-emojis-terminal");
    let (mut terminal, tty) = crate::common::pty();
    let mut command = command(&dir);
    command
        .env_remove("KIRI_READING")
        .args(["--list-emojis", "-P", "--mode", "kitty"])
        .args(args)
        .stdout(Stdio::from(tty));
    // SAFETY: setsid is async-signal-safe and touches no memory.
    unsafe {
        command.pre_exec(|| {
            rustix::process::setsid()?;
            Ok(())
        });
    }
    let mut child = command.spawn().unwrap();
    // The command holds the terminal's other side; reading ends when no
    // one does.
    drop(command);
    let pid = rustix::process::Pid::from_child(&child);
    let output = crate::common::read_terminal(
        &mut terminal,
        &mut child,
        Duration::from_secs(60),
        |seen, _, _| {
            if enough(&text(seen)) {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            }
        },
    );
    let _ = child.wait();
    text(&output)
}

/// The start of kitty's graphics sequences: reading mode draws its text
/// as images, and the text layout draws none for a list of emoji.
const GRAPHICS: &str = "\x1b_G";

/// In a terminal that draws images the list is text, to copy from, unless
/// reading mode is named.
#[test]
fn a_terminal_gets_the_list_as_text_unless_reading_mode_is_named() {
    let output = in_terminal(&[], |seen| seen.contains(GRAPHICS));
    assert!(!output.contains(GRAPHICS), "reading mode: {output:.300?}");
    assert!(output.contains("smile"), "{output:.300?}");
}

#[test]
fn a_terminal_gets_the_list_in_reading_mode_when_it_is_named() {
    let output = in_terminal(&["--reading"], |seen| seen.contains(GRAPHICS));
    assert!(output.contains(GRAPHICS), "no image: {output:.300?}");
}

/// The alternate screen, which the pager draws on.
const ENTER: &str = "\x1b[?1049h";

/// `kiri --list-emojis` with `args` in a terminal of 40 × 5 cells that
/// keys can be typed on, as `--doctor` is run in `cli_pager.rs`. Types `q`
/// once the pager has opened, or kills kiri after a minute. Returns how it
/// exited and what it wrote to the terminal.
fn in_terminal_with_keys(args: &[&str]) -> (std::process::ExitStatus, String) {
    use std::os::fd::BorrowedFd;
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use std::time::Duration;

    let dir = Scratch::new("list-emojis-keys");
    let (mut terminal, tty) = crate::common::pty();
    let window = rustix::termios::Winsize {
        ws_col: 40,
        ws_row: 5,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    rustix::termios::tcsetwinsize(&tty, window).unwrap();
    let mut kiri = command(&dir);
    kiri.env_remove("KIRI_PAGING")
        .env_remove("KIRI_READING")
        .args(["--list-emojis", "--mode", "ansi"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(tty));
    // SAFETY: setsid and ioctl are async-signal-safe and touch no memory.
    unsafe {
        kiri.pre_exec(|| {
            rustix::process::setsid()?;
            // Standard output is the terminal by now.
            rustix::process::ioctl_tiocsctty(BorrowedFd::borrow_raw(1))?;
            Ok(())
        });
    }
    let mut child = kiri.spawn().unwrap();
    drop(kiri);
    let pid = rustix::process::Pid::from_child(&child);
    let mut typed = false;
    let output = crate::common::read_terminal(
        &mut terminal,
        &mut child,
        Duration::from_secs(60),
        |seen, terminal, _| {
            use std::io::Write;
            if !typed && text(seen).contains("\x1b[?2026l") {
                typed = true;
                let _ = terminal.write_all(b"q");
            }
        },
    );
    let status = match child.try_wait().unwrap() {
        Some(status) => status,
        None => {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            child.wait().unwrap()
        }
    };
    (status, text(&output))
}

/// With paging on `auto` the list is long enough to open the pager, unlike
/// the doctor report, which is paged only with `always`.
#[test]
fn the_list_is_paged_when_paging_is_auto() {
    let (status, seen) = in_terminal_with_keys(&[]);
    assert!(status.success(), "{status:?}: {seen:.300?}");
    assert!(seen.contains(ENTER), "not paged: {seen:.300?}");
}

/// `kiri --list-code-themes` in a pipe: one line per code theme, its name
/// as the theme file takes it, then `dark` or `light` by the theme's own
/// background. There is no heading line.
#[test]
fn code_themes_are_one_line_each_with_dark_or_light() {
    let out = list_option("--list-code-themes", &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 28, "{stdout}");
    for expected in [
        "base16-eighties.dark\tdark",
        "base16-ocean.light\tlight",
        "GitHub\tlight",
        "InspiredGitHub\tlight",
        "OneHalfDark\tdark",
        "OneHalfLight\tlight",
        "Solarized (dark)\tdark",
        "Solarized (light)\tlight",
    ] {
        assert!(lines.contains(&expected), "{expected:?} missing: {stdout}");
    }
    // The four themes left out of the list are not offered.
    for left_out in ["ansi", "base16", "base16-256", "DarkNeon"] {
        assert!(
            !lines
                .iter()
                .any(|line| line.split('\t').next() == Some(left_out)),
            "{left_out} listed"
        );
    }
    for line in lines {
        assert_eq!(line.split('\t').count(), 2, "{line:?}");
    }
}

/// Each list option shows no file and no other report, so a file, a format,
/// `--doctor`, `--raw`, `--completions` or another list option with it is a
/// usage error.
#[test]
fn each_list_option_conflicts_with_the_other_options() {
    let lists = [
        "--list-emojis",
        "--list-code-themes",
        "--list-formats",
        "--list-languages",
    ];
    for list in lists {
        let mut others: Vec<Vec<&str>> = vec![
            vec!["README.md"],
            vec!["--format", "csv"],
            vec!["--doctor"],
            vec!["--raw"],
            vec!["--completions", "bash"],
        ];
        others.extend(
            lists
                .into_iter()
                .filter(|other| *other != list)
                .map(|other| vec![other]),
        );
        for other in others {
            let dir = Scratch::new("list-conflicts");
            // In both orders: the list first, and the other arguments first.
            let mut forward = vec![list];
            forward.extend(other.iter().copied());
            let mut backward: Vec<&str> = other.clone();
            backward.push(list);
            for args in [forward, backward] {
                let out = command(&dir).args(&args).output().unwrap();
                let stderr = text(&out.stderr);
                assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
                assert!(stderr.contains("cannot be used with"), "{args:?}: {stderr}");
            }
        }
    }
}

/// `kiri --list-formats` in a pipe: the names `--format` takes, each with
/// its phrase after a tab, empty when it has none. The table's formats come
/// first, then the raster image formats this build decodes, by their usual
/// extension. There is no heading line.
#[test]
fn formats_are_one_line_each_with_the_phrase() {
    let out = list_option("--list-formats", &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.first(), Some(&"markdown\t"), "{stdout}");
    for expected in [
        "markdown\t",
        "text\tthe file as it is, without rendering it",
        "image\t",
        "pdf\t",
        "svg\t",
        "png\t",
        "jpg\t",
        "gif\t",
        "webp\t",
    ] {
        assert!(lines.contains(&expected), "{expected:?} missing: {stdout}");
    }
    // Kiri takes these, but this build cannot decode them.
    for left_out in ["avif", "exr", "hdr", "ff"] {
        let prefix = format!("{left_out}\t");
        assert!(
            !lines.iter().any(|line| line.starts_with(&prefix)),
            "{left_out} listed: {stdout}"
        );
    }
    for line in lines {
        assert_eq!(line.split('\t').count(), 2, "{line:?}");
    }
}

/// `kiri --list-languages` in a pipe: one line per language, its grammar's
/// name, the names a fence can give it and its file extensions, the names
/// and the extensions each separated by spaces. The lines are sorted by the
/// name without regard to case, and there is no heading line.
#[test]
fn languages_are_one_line_each_with_names_and_extensions() {
    let out = list_option("--list-languages", &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    let rust = lines
        .iter()
        .find(|line| line.starts_with("Rust\t"))
        .unwrap_or_else(|| panic!("no Rust line: {stdout}"));
    let fields: Vec<&str> = rust.split('\t').collect();
    assert!(fields[1].split(' ').any(|name| name == "rust"), "{rust:?}");
    assert!(fields[2].split(' ').any(|ext| ext == "rs"), "{rust:?}");
    for line in &lines {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3, "{line:?}");
        assert!(!fields[0].is_empty(), "{line:?}");
    }
    let names: Vec<String> = lines
        .iter()
        .map(|line| line.split('\t').next().unwrap().to_lowercase())
        .collect();
    assert!(
        names.windows(2).all(|pair| pair[0] <= pair[1]),
        "not sorted"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("Plain Text\t")),
        "{stdout}"
    );
}

/// A usage error names the options that were typed and no other list option:
/// `--format md --list-emojis` names `--list-emojis`, not the other three.
#[test]
fn a_usage_error_names_only_the_list_option_typed() {
    let lists = [
        "--list-emojis",
        "--list-code-themes",
        "--list-formats",
        "--list-languages",
    ];
    for list in lists {
        let others = lists.iter().filter(|other| **other != list);
        let mut cases: Vec<Vec<&str>> = vec![
            vec!["--format", "md", list],
            vec!["--doctor", list],
            vec!["--raw", list],
            vec!["--completions", "bash", list],
            vec!["README.md", list],
        ];
        cases.extend(others.map(|other| vec![list, *other]));
        for args in cases {
            let dir = Scratch::new("list-error-names");
            let out = command(&dir).args(&args).output().unwrap();
            let stderr = text(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
            let error = stderr.split("\n\nUsage").next().unwrap();
            for other in lists.iter().filter(|other| **other != list) {
                let named = args.contains(other);
                assert!(
                    named || !error.contains(other),
                    "{args:?} names {other}: {error}"
                );
            }
        }
    }
}
