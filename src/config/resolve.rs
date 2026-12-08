//! Resolving: the setting that the flags, the environment, the file and the
//! default choose between them.
//!
//! `resolve` and `variable` choose a setting's value, and `theme_source`
//! the theme's source; `settings` makes all of the settings from the
//! choices. `resolve_for_run` is what a run takes from the options, the
//! environment and the file, with whether reading mode was named, on or off;
//! and `load_theme` loads the theme.

use std::path::{Path, PathBuf};

use super::environment::{Environment, directory};
use super::file::Reader;
use super::registry::{Choices, Config, Options, Settings, choose, choose_with};
use super::types::{Env, Origin, Setting, ThemeSource, Value, is_name};
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::theme::{Paper, Theme};

/// What a theme value is: a name when it has no path separator and no
/// `.toml` ending, which is `NAME.toml` in the themes directory, or else
/// the built-in paper theme `light` or `dark`, and else `Unknown`. A value
/// with a path separator or a `.toml` ending is a path.
fn theme_value(value: &Path, env: &Environment, reader: &Reader) -> ThemeSource {
    let name = value.to_str().filter(|_| is_name(value));
    let Some(name) = name else {
        return ThemeSource::File(value.to_owned());
    };
    let themes = directory(env).map(|dir| dir.value.join("themes"));
    let path = themes.as_ref().map(|dir| dir.join(format!("{name}.toml")));
    if let Some(path) = path.filter(|path| (reader.is_file)(path)) {
        return ThemeSource::Named {
            name: name.to_owned(),
            path,
        };
    }
    match name {
        "light" => ThemeSource::Paper(Paper::Light),
        "dark" => ThemeSource::Paper(Paper::Dark),
        _ => {
            let mut names = vec!["dark".to_owned(), "light".to_owned()];
            let files = themes.and_then(|dir| (reader.list)(&dir).ok());
            for path in files.into_iter().flatten() {
                let stem = path.file_stem().and_then(|stem| stem.to_str());
                if path.extension().is_some_and(|ext| ext == "toml")
                    && let Some(stem) = stem
                {
                    names.push(stem.to_owned());
                }
            }
            names.sort();
            names.dedup();
            let message = format!(
                "theme `{name}` is not one of the themes: {} \
                 (for a file in this directory, write ./{name})",
                names.join(", ")
            );
            ThemeSource::Unknown {
                name: name.to_owned(),
                message,
            }
        }
    }
}

/// Chooses the theme and tells where it comes from, strongest first:
/// `--theme` (`--light` and `--dark` are `--theme light` and `--theme
/// dark`), `KIRI_THEME` when it is not empty, the configuration file,
/// `theme.toml` in the configuration directory when it exists, the built-in
/// theme. The first three take a name or a path.
pub(super) fn theme_source(
    options: &Options,
    env: &Environment,
    config: &Config,
    reader: &Reader,
) -> Setting<ThemeSource> {
    let theme =
        (options.theme.clone()).map(|theme| theme.map(|theme| theme_value(&theme, env, reader)));
    let name = "KIRI_THEME";
    let variable = |_: &mut Vec<Diagnostic>| {
        let path = env.get(name).filter(|path| !path.is_empty())?;
        let theme = theme_value(Path::new(path), env, reader);
        Some(Setting::new(theme, Origin::Environment(name)))
    };
    let file = directory(env).map(|dir| dir.value.join("theme.toml"));
    let default = match file.filter(|path| (reader.exists)(path)) {
        Some(path) => ThemeSource::DefaultFile(path),
        None => ThemeSource::BuiltIn,
    };
    let file = config
        .theme
        .as_deref()
        .map(|theme| theme_value(theme, env, reader));
    resolve(theme, variable, file, default, &mut Vec::new())
}

/// A setting and where it comes from, strongest first: the command line
/// (`flag`), the environment (`variable`, read only without the flag),
/// the configuration file (`file`), `default`. What the variable has to
/// say about a value it leaves out goes in `warnings`.
pub(super) fn resolve<T>(
    flag: Option<Setting<T>>,
    variable: impl FnOnce(&mut Vec<Diagnostic>) -> Option<Setting<T>>,
    file: Option<T>,
    default: T,
    warnings: &mut Vec<Diagnostic>,
) -> Setting<T> {
    flag.or_else(|| variable(warnings))
        .or_else(|| file.map(|value| Setting::new(value, Origin::File)))
        .unwrap_or_else(|| Setting::new(default, Origin::Default))
}

/// The environment variable `var`, for `resolve`, which takes the names
/// and the aliases of `T`'s values; empty is unset. Any other value is
/// left out with a warning.
pub(super) fn variable<T: Value>(
    env: &Environment,
    var: Env,
) -> impl FnOnce(&mut Vec<Diagnostic>) -> Option<Setting<T>> {
    move |warnings| {
        let name = var.name()?;
        let value = env.get(name).filter(|value| !value.is_empty())?;
        let chosen = value.to_str().and_then(T::from_text);
        if chosen.is_none() {
            warnings.push(Diagnostic::new(
                Code::Config,
                format!(
                    "{name}: `{}` is not {}; left out",
                    value.to_string_lossy(),
                    T::expected(),
                ),
            ));
        }
        let invert = |value: T| {
            if var.inverted() {
                value.inverted()
            } else {
                value
            }
        };
        chosen.map(|value| Setting::new(invert(value), Origin::Environment(name)))
    }
}

/// The warnings about settings that were left out, and the settings that
/// `options`, `env` and `config` choose, with the theme loaded. The
/// warnings come back even when the theme does not load.
#[cfg(test)]
pub fn settings(
    options: &Options,
    env: &Environment,
    config: &Config,
    reader: &Reader,
) -> (Vec<Diagnostic>, Result<Settings, String>) {
    let (warnings, settings, _) = chosen(options, env, config, reader);
    (warnings, settings)
}

/// What `settings` gives, and the source of the theme that was chosen.
fn chosen(
    options: &Options,
    env: &Environment,
    config: &Config,
    reader: &Reader,
) -> (Vec<Diagnostic>, Result<Settings, String>, ThemeSource) {
    let mut choices = choose_with(options, env, config, reader);
    let warnings = std::mem::take(&mut choices.warnings);
    let settings = load_theme(&choices.theme.value, reader).map(|theme| choices.with_theme(theme));
    (warnings, settings, choices.theme.value)
}

/// What a run of kiri takes from the command line, the environment and the
/// configuration file.
pub struct Resolved {
    /// Warnings about the settings that were left out.
    pub warnings: Vec<Diagnostic>,
    /// The settings; or why they could not be resolved, with the settings
    /// from the options and the environment alone and the default theme.
    pub settings: Result<Settings, (String, Settings)>,
    /// Whether reading mode is named, with `--reading`,
    /// `KIRI_READING` or the configuration file, in either direction, and
    /// not left to the default.
    pub reading_named: bool,
    /// The theme's file, when the theme has one: the path the theme is
    /// resolved to, whether or not it could be loaded. A theme by name that
    /// is not in the themes directory has none, and nor does the built-in
    /// theme.
    pub theme_path: Option<PathBuf>,
}

/// Resolves the settings for a run from `options`, `env` and the
/// configuration file, reading the disk through `reader`.
pub fn resolve_for_run(options: &Options, env: &Environment, reader: &Reader) -> Resolved {
    let config = super::file::load(env, reader);
    let (warnings, settings, theme) = match &config {
        Ok(config) => chosen(options, env, config, reader),
        // The theme the options and the environment choose, as the settings
        // without the file have it.
        Err(error) => {
            let theme = choose_with(options, env, &Config::default(), reader).theme;
            (Vec::new(), Err(error.clone()), theme.value)
        }
    };
    let config = config.unwrap_or_default();
    Resolved {
        warnings,
        settings: settings.map_err(|error| {
            let without = choose(options, env, &Config::default());
            (error, without.with_theme(Theme::default()))
        }),
        reading_named: reading_named(options, env, &config),
        theme_path: theme.path().map(Path::to_owned),
    }
}

/// Whether `options`, `env` or `config` name reading mode, on or off, and
/// do not leave it to the default.
pub fn reading_named(options: &Options, env: &Environment, config: &Config) -> bool {
    choose(options, env, config).reading_named()
}

impl Choices {
    /// Whether reading mode was named, with `--reading` or `--no-reading`,
    /// `KIRI_READING` or `reading` in the configuration file, on or off:
    /// not left to the default. A run tells that it cannot show reading
    /// mode only when it is named and on, and shows a report in reading
    /// mode only then too.
    pub fn reading_named(&self) -> bool {
        self.reading.origin != Origin::Default
    }
}

/// The theme that `source` names, its file read through `reader`.
pub fn load_theme(source: &ThemeSource, reader: &Reader) -> Result<Theme, String> {
    match source {
        ThemeSource::File(path)
        | ThemeSource::DefaultFile(path)
        | ThemeSource::Named { path, .. } => crate::load::theme::load(path, &*reader.read),
        ThemeSource::Unknown { message, .. } => Err(message.clone()),
        ThemeSource::BuiltIn => Ok(Theme::default()),
        ThemeSource::Paper(paper) => Ok(Theme::paper(*paper)),
    }
}
