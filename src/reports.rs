//! The reports that kiri writes itself instead of reading them from a file:
//! `--doctor` and the `--list-` lists. `--doctor` tells what kiri found out
//! about the terminal, the configuration and the theme. Each is rendered for
//! a terminal and written as plain text otherwise.
//!
//! What does not belong here is the content of a report, which the library
//! makes (`kiri::doctor` and `kiri::list`), nor the showing of a document,
//! which goes through the same route as a file, `frontend::show_document`.
//!
//! A new report that kiri writes itself goes here, with its content in the
//! library.

use std::io::Write;

use kiri::doctor::{Facts, Output};
use kiri::frontend::{Failure, Platform, show_document, shown};
use kiri::session::plan;
use kiri::typeset::theme::Theme;

use crate::Real;
use crate::cli::{Cli, followed, options};

/// Writes the `--doctor` report: rendered for a terminal, as Markdown
/// otherwise or with `--raw`.
/// Problems with the configuration file and the theme are part of the
/// report instead of errors, and kiri goes on without them.
pub(crate) fn doctor(real: &Real, cli: &Cli) -> Result<(), Failure> {
    let env = real.environment();
    let reader = kiri::frontend::reader(real);
    let (config, config_error) = match kiri::config::load(env, &reader) {
        Ok(config) => (config, None),
        Err(error) => (Default::default(), Some(error)),
    };
    let choices = kiri::config::choose_with(&options(cli), env, &config, &reader);
    let (theme, theme_error) = match kiri::config::load_theme(&choices.theme.value, &reader) {
        Ok(theme) => (theme, None),
        Err(error) => (Theme::default(), Some(error)),
    };
    let passthrough = choices.passthrough.value;
    let detection = kiri::term::examine(
        choices.mode.value,
        choices.width.value,
        env,
        passthrough,
        choices.colors.value,
    );
    let output = match (cli.raw, real.stdout_is_terminal()) {
        (true, _) => Output::Raw,
        (false, true) => Output::Rendered,
        (false, false) => Output::Markdown,
    };
    let markdown = kiri::doctor::report(&Facts {
        env,
        detection: &detection,
        choices: &choices,
        theme: &theme,
        config_error,
        theme_error,
        output,
    });
    if output != Output::Rendered {
        let mut out = real.stdout();
        return shown(
            out.write_all(markdown.as_bytes())
                .and_then(|()| out.flush()),
        );
    }
    let document = kiri::typeset::parse::parse(&markdown);
    let settings = choices.with_theme(theme);
    // The report is paged only when paging is always.
    let paging = plan::only_always(settings.paging);
    let follow = followed(cli);
    show_document(
        real,
        follow,
        choices.reading_named(),
        "kiri --doctor",
        document,
        settings,
        paging,
        (detection.caps, detection.sending),
    )
}

/// Shows the list that a `--list-` option names, or `None` when `cli` names
/// none: a rendered document for a terminal, one line per item otherwise.
pub(crate) fn list(real: &Real, cli: &Cli) -> Option<Result<(), Failure>> {
    let (title, lines, document) = if cli.list_emojis {
        (
            "kiri --list-emojis",
            kiri::list::emoji_lines(),
            kiri::list::emoji_document(),
        )
    } else if cli.list_code_themes {
        (
            "kiri --list-code-themes",
            kiri::list::code_theme_lines(),
            kiri::list::code_theme_document(),
        )
    } else if cli.list_formats {
        (
            "kiri --list-formats",
            kiri::list::format_lines(),
            kiri::list::format_document(),
        )
    } else if cli.list_languages {
        (
            "kiri --list-languages",
            kiri::list::language_lines(),
            kiri::list::language_document(),
        )
    } else {
        return None;
    };
    Some(show_list(real, cli, title, lines, document))
}

/// Shows a list of values: `lines` to a pipe or a file, one line per item,
/// and `document` in a terminal, under the name `title` in the status
/// line of the pager.
fn show_list(
    real: &Real,
    cli: &Cli,
    title: &str,
    lines: String,
    document: String,
) -> Result<(), Failure> {
    if !real.stdout_is_terminal() {
        let mut out = real.stdout();
        return shown(out.write_all(lines.as_bytes()).and_then(|()| out.flush()));
    }
    let env = real.environment();
    let resolved = kiri::config::resolve_for_run(&options(cli), env, &kiri::frontend::reader(real));
    (resolved.warnings.iter())
        .for_each(|warning| eprintln!("kiri: {}", kiri::term::printable(&warning.to_string())));
    let settings = resolved.settings.map_err(|(error, _)| error)?;
    let caps = real.capabilities(
        settings.mode,
        settings.width,
        settings.passthrough,
        settings.colors,
    );
    let document = kiri::typeset::parse::parse(&document);
    let follow = followed(cli);
    let paging = settings.paging;
    show_document(
        real,
        follow,
        resolved.reading_named,
        title,
        document,
        settings,
        paging,
        caps,
    )
}
