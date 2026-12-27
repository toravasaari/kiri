use super::*;
use crate::session::settings::{
    Follow, FollowJump, ImageMode, InitialLoad, Paging, SearchCase, SettingChange, SettingEffect,
    Toc,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::term::Mode;
use crate::typeset::caps::Depth;
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::inputs::{
    Bidi, FrontMatterStyle, Headings, HiddenCharacters, RenderErrors, TableRows,
};
use crate::typeset::parse::{HtmlLevel, HtmlTags};
use crate::typeset::theme::{Paper, Theme};

/// The real disk, for the tests that put files on it.
fn disk() -> Reader<'static> {
    Reader {
        read: Box::new(|path| std::fs::read_to_string(path)),
        is_file: Box::new(|path| path.is_file()),
        exists: Box::new(|path| path.exists()),
        list: Box::new(|path| {
            std::fs::read_dir(path)?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect()
        }),
    }
}

/// `super::settings` on the real disk.
fn settings(
    options: &Options,
    env: &Environment,
    config: &Config,
) -> (Vec<Diagnostic>, Result<Settings, String>) {
    super::settings(options, env, config, &disk())
}

/// `super::load_theme` on the real disk.
fn load_theme(source: &ThemeSource) -> Result<Theme, String> {
    super::load_theme(source, &disk())
}

/// `super::resolve_for_run` on the real disk.
fn resolve_for_run(options: &Options, env: &Environment) -> Resolved {
    super::resolve_for_run(options, env, &disk())
}

fn env(home: Option<&str>, xdg: Option<&str>) -> Environment {
    Environment {
        home: home.map(OsString::from),
        xdg_config_home: xdg.map(OsString::from),
        ..Environment::default()
    }
}

#[test]
fn each_variable_is_read_and_got_by_its_name() {
    let env = Environment::read(|name| Some(OsString::from(format!("<{name}>"))));
    for (name, field) in [
        ("HOME", &env.home),
        ("XDG_CONFIG_HOME", &env.xdg_config_home),
        ("TMPDIR", &env.tmpdir),
        ("NPM_CONFIG_PREFIX", &env.npm_config_prefix),
        ("VTE_VERSION", &env.vte_version),
        ("KONSOLE_VERSION", &env.konsole_version),
        ("ALACRITTY_WINDOW_ID", &env.alacritty_window_id),
    ] {
        let value = OsString::from(format!("<{name}>"));
        assert_eq!(field.as_ref(), Some(&value), "{name}");
        assert_eq!(env.get(name), Some(value.as_os_str()), "{name}");
    }
    assert_eq!(env.get("SHELL"), None);
}

#[test]
fn the_variables_of_the_settings_come_from_the_registry() {
    let env = Environment::read(|name| Some(OsString::from(format!("<{name}>"))));
    let names: Vec<&str> = SETTINGS
        .iter()
        .filter_map(|entry| entry.env.name())
        .collect();
    assert!(names.contains(&"KIRI_PAGING") && names.contains(&"KIRI_NO_IMAGES"));
    for name in names {
        let value = OsString::from(format!("<{name}>"));
        assert_eq!(env.get(name), Some(value.as_os_str()), "{name}");
    }
}

#[test]
fn a_setting_is_named_after_its_key() {
    // `diagrams.timeout` is `diagram_timeout`, and the key `diagrams` alone
    // is `diagrams`; `markdown.html` is `markdown_html`. A key with a
    // `<language>` in it is a table of languages, whose settings are maps.
    for entry in SETTINGS {
        let Some(key) = entry.key.filter(|key| !key.contains('<')) else {
            continue;
        };
        let name = key
            .replace("diagrams.", "diagram_")
            .replace("markdown.", "markdown_")
            .replace("pdf.", "pdf_");
        assert_eq!(entry.field, name, "{key}");
    }
}

#[test]
fn the_registry_has_each_setting_once() {
    let mut fields: Vec<&str> = SETTINGS.iter().map(|entry| entry.field).collect();
    fields.sort_unstable();
    let count = fields.len();
    fields.dedup();
    assert_eq!(fields.len(), count);
    let mut flags: Vec<&str> = SETTINGS.iter().filter_map(|entry| entry.flag).collect();
    flags.sort_unstable();
    let count = flags.len();
    flags.dedup();
    assert_eq!(flags.len(), count);
}

#[test]
fn the_directory_is_under_xdg_config_home() {
    assert_eq!(
        directory(&env(Some("/home/u"), Some("/xdg"))).map(|dir| dir.value),
        Some(PathBuf::from("/xdg/kiri"))
    );
}

#[test]
fn the_directory_falls_back_to_dot_config_in_home() {
    let expected = Some(PathBuf::from("/home/u/.config/kiri"));
    let dir = |home, xdg| directory(&env(home, xdg)).map(|dir| dir.value);
    assert_eq!(dir(Some("/home/u"), None), expected);
    assert_eq!(dir(Some("/home/u"), Some("")), expected);
}

#[test]
fn the_directory_tells_where_it_comes_from() {
    let origin = |home, xdg| directory(&env(home, xdg)).unwrap().origin;
    assert_eq!(
        origin(Some("/home/u"), Some("/xdg")),
        Origin::Environment("XDG_CONFIG_HOME")
    );
    assert_eq!(
        origin(None, Some("/xdg")),
        Origin::Environment("XDG_CONFIG_HOME")
    );
    assert_eq!(origin(Some("/home/u"), None), Origin::Default);
    assert_eq!(origin(Some("/home/u"), Some("")), Origin::Default);
    assert_eq!(
        file(&env(Some("/home/u"), Some("/xdg"))).map(|file| file.origin),
        Some(Origin::Environment("XDG_CONFIG_HOME"))
    );
}

#[test]
fn there_is_no_directory_without_home_or_xdg_config_home() {
    assert_eq!(directory(&env(None, None)), None);
    assert_eq!(directory(&env(None, Some(""))), None);
}

#[test]
fn the_cache_directory_is_under_xdg_cache_home_or_dot_cache() {
    let env = |home: Option<&str>, cache: Option<&str>| Environment {
        home: home.map(OsString::from),
        xdg_cache_home: cache.map(OsString::from),
        ..Environment::default()
    };
    let cache = |home, cache| cache_directory(&env(home, cache));
    let dot_cache = Some(PathBuf::from("/home/u/.cache/kiri"));
    assert_eq!(
        cache(Some("/home/u"), Some("/c")),
        Some(PathBuf::from("/c/kiri"))
    );
    assert_eq!(cache(None, Some("/c")), Some(PathBuf::from("/c/kiri")));
    assert_eq!(cache(Some("/home/u"), None), dot_cache);
    assert_eq!(cache(Some("/home/u"), Some("")), dot_cache);
    assert_eq!(cache(None, None), None);
}

#[test]
fn a_relative_xdg_config_home_is_ignored() {
    // As XDG_CACHE_HOME is.
    let relative = env(Some("/home/u"), Some("config"));
    assert_eq!(
        directory(&relative),
        Some(Setting::new(
            PathBuf::from("/home/u/.config/kiri"),
            Origin::Default
        ))
    );
    assert_eq!(directory(&env(None, Some("config"))), None);
}

#[test]
fn an_empty_or_relative_home_is_not_set() {
    // As a relative XDG_CONFIG_HOME and XDG_CACHE_HOME are not, so
    // that kiri makes no files under the current directory.
    for home in ["", "home", ".", "./u"] {
        let env = env(Some(home), None);
        assert_eq!(directory(&env), None, "{home:?}");
        assert_eq!(cache_directory(&env), None, "{home:?}");
        let error = parse("theme = \"~/t.toml\"\n", Path::new("/c"), &env).unwrap_err();
        assert!(error.contains("HOME is not set"), "{home:?}: {error}");
        assert_eq!(home_directory(&env), None, "{home:?}");
    }
    let env = env(Some("/home/u"), None);
    assert_eq!(home_directory(&env), Some(PathBuf::from("/home/u")));
}

#[test]
fn the_cache_and_temporary_directories_tell_where_they_come_from() {
    let env = |cache: Option<&str>, tmp: Option<&str>| Environment {
        home: Some("/home/u".into()),
        xdg_cache_home: cache.map(OsString::from),
        tmpdir: tmp.map(OsString::from),
        ..Environment::default()
    };
    let cache = |cache| cache_directory_setting(&env(cache, None));
    let variable = Origin::Environment("XDG_CACHE_HOME");
    let dot_cache = PathBuf::from("/home/u/.cache/kiri");
    assert_eq!(
        cache(Some("/c")),
        Some(Setting::new(PathBuf::from("/c/kiri"), variable))
    );
    assert_eq!(
        cache(Some("c")),
        Some(Setting::new(dot_cache, Origin::Default))
    );
    let temp = |tmp| temp_directory_setting(&env(None, tmp));
    let variable = Origin::Environment("TMPDIR");
    // Relative is not left out, as the standard library does not.
    assert_eq!(temp(Some("t")), Setting::new(PathBuf::from("t"), variable));
    assert_eq!(
        temp(Some("/t")),
        Setting::new(PathBuf::from("/t"), variable)
    );
    let tmp = Setting::new(PathBuf::from("/tmp"), Origin::Default);
    assert_eq!(temp(Some("")), tmp);
    assert_eq!(temp(None), tmp);
    assert_eq!(temp_directory(&env(None, Some("/t"))), PathBuf::from("/t"));
}

#[test]
fn a_relative_xdg_cache_home_is_ignored() {
    // The XDG base directory specification calls a relative path
    // invalid.
    let env = |home: Option<&str>| Environment {
        home: home.map(OsString::from),
        xdg_cache_home: Some(OsString::from("cache")),
        ..Environment::default()
    };
    assert_eq!(
        cache_directory(&env(Some("/home/u"))),
        Some(PathBuf::from("/home/u/.cache/kiri"))
    );
    assert_eq!(cache_directory(&env(None)), None);
}

#[test]
fn the_default_file_is_optional_config_toml_in_the_directory() {
    assert_eq!(
        file(&env(Some("/home/u"), None)),
        Some(ConfigFile {
            path: PathBuf::from("/home/u/.config/kiri/config.toml"),
            required: false,
            origin: Origin::Default,
        })
    );
    assert_eq!(file(&env(None, None)), None);
}

#[test]
fn kiri_config_names_a_file_that_must_exist() {
    let mut env = env(Some("/home/u"), Some("/xdg"));
    env.kiri_config = Some("/elsewhere/kiri.toml".into());
    assert_eq!(
        file(&env),
        Some(ConfigFile {
            path: PathBuf::from("/elsewhere/kiri.toml"),
            required: true,
            origin: Origin::Environment("KIRI_CONFIG"),
        })
    );
}

#[test]
fn an_empty_kiri_config_is_unset() {
    let mut env = env(Some("/home/u"), None);
    env.kiri_config = Some("".into());
    assert_eq!(
        file(&env).map(|file| file.path),
        Some(PathBuf::from("/home/u/.config/kiri/config.toml"))
    );
}

#[test]
fn an_empty_file_sets_nothing() {
    assert_eq!(
        parse("", Path::new("/c"), &Environment::default()),
        Ok(Config::default())
    );
}

#[test]
fn a_relative_theme_is_in_the_configuration_files_directory() {
    let config = parse(
        "theme = \"themes/paper.toml\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap();
    assert_eq!(config.theme, Some(PathBuf::from("/c/themes/paper.toml")));
    let config = parse(
        "theme = \"/abs/paper.toml\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap();
    assert_eq!(config.theme, Some(PathBuf::from("/abs/paper.toml")));
}

#[test]
fn a_theme_under_tilde_is_in_the_home_directory() {
    let home = env(Some("/home/u"), Some("/xdg"));
    let config = parse("theme = \"~/themes/paper.toml\"\n", Path::new("/c"), &home).unwrap();
    assert_eq!(
        config.theme,
        Some(PathBuf::from("/home/u/themes/paper.toml"))
    );
    // Only a leading `~/` is the home directory.
    let config = parse("theme = \"~user/t.toml\"\n", Path::new("/c"), &home).unwrap();
    assert_eq!(config.theme, Some(PathBuf::from("/c/~user/t.toml")));
    let config = parse("theme = \"a/~/t.toml\"\n", Path::new("/c"), &home).unwrap();
    assert_eq!(config.theme, Some(PathBuf::from("/c/a/~/t.toml")));
    // A bare `~` names no file under the home directory.
    let config = parse("theme = \"~\"\n", Path::new("/c"), &home).unwrap();
    assert_eq!(config.theme, Some(PathBuf::from("/c/~")));
}

#[test]
fn a_theme_under_tilde_needs_home() {
    for home in [None, Some("")] {
        let error = parse(
            "theme = \"~/t.toml\"\n",
            Path::new("/c"),
            &env(home, Some("/xdg")),
        )
        .unwrap_err();
        assert!(error.contains("HOME"), "{error}");
    }
}

#[test]
fn rejects_unknown_keys_and_wrong_types() {
    let error = parse(
        "colour = \"blue\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap_err();
    assert!(error.contains("unknown field `colour`"), "{error}");
    let error = parse("theme = 1\n", Path::new("/c"), &Environment::default()).unwrap_err();
    assert!(error.contains("invalid type"), "{error}");
}

/// The text of each of `warnings`, as standard error tells them.
fn texts(warnings: &[Diagnostic]) -> Vec<String> {
    warnings.iter().map(ToString::to_string).collect()
}

/// No environment variable, for `resolve`.
fn unset<T>(_: &mut Vec<Diagnostic>) -> Option<Setting<T>> {
    None
}

/// `value` from the flag `name`, as the command line gives it.
fn flag<T>(value: T, name: &'static str) -> Option<Setting<T>> {
    Some(Setting::new(value, Origin::Flag(name)))
}

/// The theme from `--theme` with `cli` or else the flag for `paper`, `env`
/// and `config`.
fn theme_source(
    cli: Option<&Path>,
    paper: Option<Paper>,
    env: &Environment,
    config: &Config,
) -> Setting<ThemeSource> {
    // `--light` and `--dark` are `--theme light` and `--theme dark`, and
    // clap does not take them with `--theme`.
    let theme = match paper {
        Some(Paper::Light) => flag(PathBuf::from("light"), "--light"),
        Some(Paper::Dark) => flag(PathBuf::from("dark"), "--dark"),
        None => cli.and_then(|path| flag(path.to_owned(), "--theme")),
    };
    let options = Options {
        theme,
        ..Options::default()
    };
    super::theme_source(&options, env, config, &disk())
}

fn with_theme(theme: &str) -> Config {
    Config {
        theme: Some(PathBuf::from(theme)),
        ..Config::default()
    }
}

#[test]
fn the_command_line_theme_is_strongest() {
    let env = env(Some("/home/u"), None);
    assert_eq!(
        theme_source(
            Some(Path::new("cli.toml")),
            None,
            &env,
            &with_theme("/c/t.toml")
        )
        .value,
        ThemeSource::File(PathBuf::from("cli.toml"))
    );
}

#[test]
fn the_configuration_file_theme_comes_before_theme_toml() {
    let env = env(Some("/home/u"), None);
    assert_eq!(
        theme_source(None, None, &env, &with_theme("/c/t.toml")).value,
        ThemeSource::File(PathBuf::from("/c/t.toml"))
    );
}

#[test]
fn the_command_line_theme_comes_before_kiri_theme() {
    let mut env = env(Some("/home/u"), None);
    env.variables.insert("KIRI_THEME", "env.toml".into());
    assert_eq!(
        theme_source(Some(Path::new("cli.toml")), None, &env, &Config::default()).value,
        ThemeSource::File(PathBuf::from("cli.toml"))
    );
}

#[test]
fn kiri_theme_comes_before_the_configuration_file() {
    let mut env = env(Some("/home/u"), None);
    env.variables.insert("KIRI_THEME", "env.toml".into());
    assert_eq!(
        theme_source(None, None, &env, &with_theme("/c/t.toml")).value,
        ThemeSource::File(PathBuf::from("env.toml"))
    );
}

#[test]
fn an_empty_kiri_theme_is_unset() {
    let mut env = env(Some("/home/u"), None);
    env.variables.insert("KIRI_THEME", "".into());
    assert_eq!(
        theme_source(None, None, &env, &with_theme("/c/t.toml")).value,
        ThemeSource::File(PathBuf::from("/c/t.toml"))
    );
}

#[test]
fn a_paper_flag_chooses_the_paper_theme() {
    let env = env(Some("/home/u"), None);
    let config = Config::default();
    assert_eq!(
        theme_source(None, Some(Paper::Dark), &env, &config).value,
        ThemeSource::Paper(Paper::Dark)
    );
}

#[test]
fn a_paper_theme_comes_before_kiri_theme_and_the_configuration_file() {
    let mut env = env(Some("/home/u"), None);
    env.variables.insert("KIRI_THEME", "env.toml".into());
    assert_eq!(
        theme_source(None, Some(Paper::Light), &env, &with_theme("/c/t.toml")).value,
        ThemeSource::Paper(Paper::Light)
    );
}

#[test]
fn theme_toml_in_the_directory_comes_before_the_built_in_theme() {
    let scratch = crate::testing::Scratch::new("config-theme-toml");
    let home = scratch.to_str().unwrap();
    let source = |home| theme_source(None, None, &env(home, None), &Config::default());
    // Only when it exists.
    let built_in = Setting::new(ThemeSource::BuiltIn, Origin::Default);
    assert_eq!(source(Some(home)), built_in);
    assert_eq!(source(None), built_in);
    let theme = scratch.join(".config/kiri/theme.toml");
    std::fs::create_dir_all(theme.parent().unwrap()).unwrap();
    std::fs::write(&theme, "").unwrap();
    let default = Setting::new(ThemeSource::DefaultFile(theme), Origin::Default);
    assert_eq!(source(Some(home)), default);
}

#[test]
fn the_images_key_turns_images_on_or_off() {
    check_key(
        |config| config.images,
        &[
            ("images = false\n", ImageMode::Off),
            ("images = true\n", ImageMode::On),
            ("images = \"auto\"\n", ImageMode::Auto),
            ("images = \"off\"\n", ImageMode::Off),
        ],
        &[],
    );
}

#[test]
fn the_paging_key_takes_always_auto_or_never() {
    check_key(
        |config| config.paging,
        &[
            ("paging = \"always\"\n", Paging::Always),
            ("paging = \"auto\"\n", Paging::Auto),
            ("paging = \"never\"\n", Paging::Never),
        ],
        &[],
    );
}

#[test]
fn the_search_case_key_takes_smart_or_literal() {
    check_key(
        |config| config.search_case,
        &[
            ("search_case = \"smart\"\n", SearchCase::Smart),
            ("search_case = \"literal\"\n", SearchCase::Literal),
        ],
        &["search_case = true\n"],
    );
}

#[test]
fn the_background_offset_key_turns_the_shade_off_on_or_off() {
    check_key(
        |config| config.background_offset,
        &[
            ("background_offset = false\n", false),
            ("background_offset = true\n", true),
        ],
        &["background_offset = \"off\"\n"],
    );
    let choices = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    assert!(choices.with_theme(Theme::default()).background_offset);
}

#[test]
fn the_search_case_is_smart_unless_the_configuration_file_says_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    let smart = Setting::new(SearchCase::Smart, Origin::Default);
    assert_eq!(choices.search_case, smart);
    let config = Config {
        search_case: Some(SearchCase::Literal),
        ..Config::default()
    };
    let choices = choose(&Options::default(), &env, &config);
    let literal = Setting::new(SearchCase::Literal, Origin::File);
    assert_eq!(choices.search_case, literal);
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.search_case, SearchCase::Literal);
}

#[test]
fn the_follow_key_takes_on_off_or_auto() {
    check_key(
        |config| config.follow,
        &[
            ("follow = \"on\"\n", Follow::On),
            ("follow = \"off\"\n", Follow::Off),
            ("follow = \"auto\"\n", Follow::Auto),
        ],
        &["follow = true\n"],
    );
}

#[test]
fn the_toc_key_takes_auto_on_or_off() {
    check_key(
        |config| config.toc,
        &[
            ("toc = \"auto\"\n", Toc::Auto),
            ("toc = \"on\"\n", Toc::On),
            ("toc = \"off\"\n", Toc::Off),
        ],
        // The bar's own words for its states are not the setting's.
        &["toc = \"open\"\n", "toc = \"closed\"\n", "toc = true\n"],
    );
}

#[test]
fn the_follow_jump_key_takes_first_last_or_most() {
    check_key(
        |config| config.follow_jump,
        &[
            ("follow_jump = \"first\"\n", FollowJump::First),
            ("follow_jump = \"last\"\n", FollowJump::Last),
            ("follow_jump = \"most\"\n", FollowJump::Most),
        ],
        &["follow_jump = \"middle\"\n"],
    );
}

#[test]
fn the_initial_load_key_takes_wait_or_background() {
    check_key(
        |config| config.initial_load,
        &[
            ("initial_load = \"wait\"\n", InitialLoad::Wait),
            ("initial_load = \"background\"\n", InitialLoad::Background),
        ],
        &["initial_load = \"later\"\n", "initial_load = true\n"],
    );
}

#[test]
fn the_initial_load_waits_unless_told_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    let wait = Setting::new(InitialLoad::Wait, Origin::Default);
    assert_eq!(choices.initial_load, wait);
    let config = Config {
        initial_load: Some(InitialLoad::Background),
        ..Config::default()
    };
    let choices = choose(&Options::default(), &env, &config);
    let file = Setting::new(InitialLoad::Background, Origin::File);
    assert_eq!(choices.initial_load, file);
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.initial_load, InitialLoad::Background);
    let flag = Setting::new(InitialLoad::Wait, Origin::Flag("--initial-load"));
    let options = Options {
        initial_load: Some(flag.clone()),
        ..Options::default()
    };
    let variable = vars(&[("KIRI_INITIAL_LOAD", "background")]);
    assert_eq!(choose(&options, &variable, &config).initial_load, flag);
}

#[test]
fn the_passthrough_key_takes_detect_none_or_tmux() {
    check_key(
        |config| config.passthrough,
        &[
            ("passthrough = \"detect\"\n", Passthrough::Detect),
            ("passthrough = \"none\"\n", Passthrough::None),
            ("passthrough = \"tmux\"\n", Passthrough::Tmux),
        ],
        &["passthrough = \"always\"\n", "passthrough = true\n"],
    );
}

#[test]
fn passthrough_detects_unless_told_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    let detect = Setting::new(Passthrough::Detect, Origin::Default);
    assert_eq!(choices.passthrough, detect);
    let config = Config {
        passthrough: Some(Passthrough::None),
        ..Config::default()
    };
    let choices = choose(&Options::default(), &env, &config);
    let file = Setting::new(Passthrough::None, Origin::File);
    assert_eq!(choices.passthrough, file);
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.passthrough, Passthrough::None);
    let flag = Setting::new(Passthrough::Tmux, Origin::Flag("--passthrough"));
    let options = Options {
        passthrough: Some(flag.clone()),
        ..Options::default()
    };
    let variable = vars(&[("KIRI_PASSTHROUGH", "detect")]);
    assert_eq!(choose(&options, &variable, &config).passthrough, flag);
}

#[test]
fn auto_follow_jumps_to_the_first_change_unless_told_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    let first = Setting::new(FollowJump::First, Origin::Default);
    assert_eq!(choices.follow_jump, first);
    let config = Config {
        follow_jump: Some(FollowJump::Most),
        ..Config::default()
    };
    let choices = choose(&Options::default(), &env, &config);
    assert_eq!(
        choices.follow_jump,
        Setting::new(FollowJump::Most, Origin::File)
    );
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.follow_jump, FollowJump::Most);
    let flag = Setting::new(FollowJump::Last, Origin::Flag("--follow-jump"));
    let options = Options {
        follow_jump: Some(flag.clone()),
        ..Options::default()
    };
    assert_eq!(choose(&options, &env, &config).follow_jump, flag);
}

#[test]
fn following_is_off_unless_the_configuration_file_or_a_flag_says_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    assert_eq!(choices.follow, Setting::new(Follow::Off, Origin::Default));
    let config = Config {
        follow: Some(Follow::Auto),
        ..Config::default()
    };
    let choices = choose(&Options::default(), &env, &config);
    assert_eq!(choices.follow, Setting::new(Follow::Auto, Origin::File));
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.follow, Follow::Auto);
    let options = Options {
        follow: Some(Setting::new(Follow::Off, Origin::Flag("-F"))),
        ..Options::default()
    };
    let choices = choose(&options, &env, &config);
    assert_eq!(
        choices.follow,
        Setting::new(Follow::Off, Origin::Flag("-F"))
    );
}

#[test]
fn the_front_matter_key_takes_table_code_hide_or_off() {
    check_key(
        |config| config.front_matter,
        &[
            ("front_matter = \"table\"\n", FrontMatter::Table),
            ("front_matter = \"code\"\n", FrontMatter::Code),
            ("front_matter = \"hide\"\n", FrontMatter::Hide),
            ("front_matter = \"off\"\n", FrontMatter::Off),
        ],
        &["front-matter = \"code\"\n"],
    );
}

#[test]
fn the_headings_key_takes_auto_sized_images_or_plain() {
    check_key(
        |config| config.headings,
        &[
            ("headings = \"auto\"\n", Headings::Auto),
            ("headings = \"sized\"\n", Headings::Sized),
            ("headings = \"images\"\n", Headings::Images),
            ("headings = \"plain\"\n", Headings::Plain),
        ],
        &["headings = \"big\"\n"],
    );
}

#[test]
fn the_animation_plays_key_takes_a_number_of_plays() {
    check_key(
        |config| config.animation_plays,
        &[
            ("animation_plays = 0\n", 0),
            ("animation_plays = 1\n", 1),
            ("animation_plays = 12\n", 12),
        ],
        &[
            "animation_plays = true\n",
            "animation_plays = -1\n",
            "animation_plays = \"three\"\n",
        ],
    );
}

#[test]
fn animations_play_three_times_unless_the_file_says_otherwise() {
    let choices = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    assert_eq!(choices.animation_plays, Setting::new(3, Origin::Default));
    let (_, settings) = settings(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    assert_eq!(settings.unwrap().animation_plays, 3);
}

#[test]
fn the_mouse_key_turns_the_mouse_on_or_off() {
    check_key(
        |config| config.mouse,
        &[("mouse = false\n", false), ("mouse = true\n", true)],
        &["mouse = \"off\"\n"],
    );
}

#[test]
fn the_diagrams_key_turns_diagrams_on_or_off() {
    check_key(
        |config| config.diagrams.enabled,
        &[("diagrams = false\n", false), ("diagrams = true\n", true)],
        &[],
    );
}

#[test]
fn the_diagrams_table_turns_diagrams_on_or_off_beside_a_language_table() {
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default());
    let enabled = |text| parsed(text).map(|config| config.diagrams.enabled);
    assert_eq!(enabled("[diagrams]\nenabled = false\n"), Ok(Some(false)));
    assert_eq!(enabled("[diagrams]\nenabled = true\n"), Ok(Some(true)));
    assert_eq!(enabled("[diagrams]\n"), Ok(None));
    let both = "[diagrams]\nenabled = false\n\n\
                    [diagrams.mermaid]\ncommand = [\"mmdc\", \"{input}\", \"{output}\"]\n";
    let config = parsed(both).map(|config| (config.diagrams.enabled, config.diagrams.commands));
    let command = ["mmdc", "{input}", "{output}"].map(String::from).to_vec();
    assert_eq!(
        config,
        Ok((
            Some(false),
            BTreeMap::from([("mermaid".to_owned(), command)])
        ))
    );
    let error = enabled("[diagrams]\nenabled = \"no\"\n").unwrap_err();
    assert!(error.contains("invalid type"), "{error}");
}

#[test]
fn the_diagrams_table_gives_the_time_limit_in_seconds() {
    let parsed = |text: &str| parse(text, Path::new("/c"), &Environment::default());
    let timeout = |text: &str| parsed(text).map(|config| config.diagrams.timeout);
    let seconds = |seconds| Ok(Some(Duration::from_secs_f64(seconds)));
    assert_eq!(timeout("[diagrams]\ntimeout = 5\n"), seconds(5.0));
    assert_eq!(timeout("[diagrams]\ntimeout = 2.5\n"), seconds(2.5));
    assert_eq!(timeout("[diagrams]\nenabled = true\n"), Ok(None));
    for wrong in ["0", "-1", "0.0", "nan", "inf", "1e300", "\"5\""] {
        let error = timeout(&format!("[diagrams]\ntimeout = {wrong}\n"));
        let error = error.unwrap_err();
        assert!(error.contains("timeout: give"), "{wrong}: {error}");
    }
    // 20 s unless the file says otherwise.
    let choices = |config: &Config| choose(&Options::default(), &Environment::default(), config);
    let default = choices(&Config::default());
    assert_eq!(
        default.diagram_timeout,
        Setting::new(Duration::from_secs(20), Origin::Default)
    );
    let config = parsed("[diagrams]\ntimeout = 3\n").unwrap();
    assert_eq!(choices(&config).diagram_timeout.origin, Origin::File);
    let settings = choices(&config).with_theme(Theme::default());
    assert_eq!(settings.diagram_timeout, Duration::from_secs(3));
}

#[test]
fn the_diagrams_table_turns_the_background_panel_off() {
    let parsed = |text: &str| parse(text, Path::new("/c"), &Environment::default());
    let panel = |text: &str| parsed(text).map(|config| config.diagrams.background_panel);
    assert_eq!(
        panel("[diagrams]\nbackground_panel = false\n"),
        Ok(Some(false))
    );
    assert_eq!(
        panel("[diagrams]\nbackground_panel = true\n"),
        Ok(Some(true))
    );
    assert_eq!(panel("[diagrams]\n"), Ok(None));
    let choices = |config: &Config| choose(&Options::default(), &Environment::default(), config);
    assert_eq!(
        choices(&Config::default()).diagram_background_panel,
        Setting::new(true, Origin::Default)
    );
    let config = parsed("[diagrams]\nbackground_panel = false\n").unwrap();
    assert_eq!(
        choices(&config).diagram_background_panel,
        Setting::new(false, Origin::File)
    );
    assert!(
        !choices(&config)
            .with_theme(Theme::default())
            .diagram_background_panel
    );
}

#[test]
fn a_diagram_language_table_turns_the_search_for_its_program_off() {
    let parsed = |text: &str| parse(text, Path::new("/c"), &Environment::default());
    let off = |text: &str| {
        parsed(text).map(|config| (config.diagrams.no_search, config.diagrams.commands))
    };
    let mermaid = BTreeSet::from(["mermaid".to_owned()]);
    assert_eq!(
        off("[diagrams.mermaid]\nauto_detect = false\n"),
        Ok((mermaid.clone(), BTreeMap::new()))
    );
    assert_eq!(
        off("[diagrams.mermaid]\nauto_detect = true\n"),
        Ok((BTreeSet::new(), BTreeMap::new()))
    );
    let both =
        "[diagrams.mermaid]\nauto_detect = false\ncommand = [\"m\", \"{input}\", \"{output}\"]\n";
    let command = ["m", "{input}", "{output}"].map(String::from).to_vec();
    assert_eq!(
        off(both),
        Ok((
            mermaid.clone(),
            BTreeMap::from([("mermaid".to_owned(), command)])
        ))
    );
    let config = parsed("[diagrams.mermaid]\nauto_detect = false\n").unwrap();
    let choices = choose(&Options::default(), &Environment::default(), &config);
    assert_eq!(choices.diagram_no_search, mermaid);
    assert_eq!(
        choices.with_theme(Theme::default()).diagram_no_search,
        mermaid
    );
    let error = off("[diagrams.mermaid]\nauto_detect = \"no\"\n").unwrap_err();
    assert!(error.contains("invalid type"), "{error}");
    let error = off("[diagrams.mermaid]\nargs = []\n").unwrap_err();
    assert!(
        error.contains("unknown field `args`, expected `command` or `auto_detect`"),
        "{error}"
    );
}

#[test]
fn a_diagram_language_table_is_named_in_any_case() {
    // As code blocks name the language.
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default());
    let config = parsed(
        "[diagrams.Mermaid]\ncommand = [\"m\", \"{input}\", \"{output}\"]\n\
             auto_detect = false\n",
    );
    let command = ["m", "{input}", "{output}"].map(String::from).to_vec();
    assert_eq!(
        config.map(|config| (config.diagrams.commands, config.diagrams.no_search)),
        Ok((
            BTreeMap::from([("mermaid".to_owned(), command)]),
            BTreeSet::from(["mermaid".to_owned()])
        ))
    );
}

#[test]
fn two_tables_for_one_language_are_an_error_naming_both() {
    // Keys that differ only in case, which TOML takes as two.
    let text = "[diagrams.Mermaid]\ncommand = [\"m\", \"{input}\", \"{output}\"]\n\n\
                    [diagrams.mermaid]\nauto_detect = false\n";
    let parsed = parse(text, Path::new("/c"), &Environment::default()).map(|_| ());
    let expected = "`Mermaid` and `mermaid` are tables for the same diagram language; \
                        give only one";
    assert!(
        parsed.as_ref().is_err_and(|error| error.contains(expected)),
        "{parsed:?}"
    );
}

#[test]
fn a_diagram_language_table_gives_its_external_command() {
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default());
    let config = parsed(
            "[diagrams.mermaid]\n\
             command = [\"mmdc\", \"-i\", \"{input}\", \"-o\", \"{output}\", \"-t\", \"{theme}\"]\n",
        )
        .unwrap();
    let command = ["mmdc", "-i", "{input}", "-o", "{output}", "-t", "{theme}"];
    assert_eq!(
        config.diagrams.commands,
        BTreeMap::from([("mermaid".to_owned(), command.map(String::from).to_vec())])
    );
    // Without a switch of its own.
    assert_eq!(config.diagrams.enabled, None);
    let choices = choose(&Options::default(), &Environment::default(), &config);
    assert_eq!(choices.diagram_commands, config.diagrams.commands);
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.diagram_commands, config.diagrams.commands);
    assert!(
        parsed("diagrams = true\n")
            .unwrap()
            .diagrams
            .commands
            .is_empty()
    );
}

#[test]
fn a_diagram_command_must_be_able_to_work() {
    let error = |text: &str| {
        parse(text, Path::new("/c"), &Environment::default())
            .map(|config| format!("{config:?}"))
            .unwrap_err()
    };
    let cases = [
        (
            "[diagrams.dot]\ncommand = [\"dot\", \"{input}\", \"{output}\"]\n",
            "unknown field `dot`, expected one of `enabled`, `timeout`, `background_panel`, `mermaid`",
        ),
        (
            "[diagrams.mermaid]\ncommand = []\n",
            "command: give the program and its arguments",
        ),
        (
            "[diagrams.mermaid]\ncommand = [\"\", \"{input}\", \"{output}\"]\n",
            "command: the program is empty",
        ),
        (
            "[diagrams.mermaid]\ncommand = [\"mmdc\", \"-o\", \"{output}\"]\n",
            "command: give {input} where the program takes its input file",
        ),
        (
            "[diagrams.mermaid]\ncommand = [\"mmdc\", \"-i\", \"{input}\"]\n",
            "command: give {output} where the program takes its output file",
        ),
        ("[diagrams.mermaid]\ncommand = \"mmdc\"\n", "invalid type"),
        ("[diagrams.mermaid]\nargs = []\n", "unknown field `args`"),
        ("diagrams = 1\n", "true or false, or a [diagrams] table"),
    ];
    for (text, expected) in cases {
        let error = error(text);
        assert!(error.contains(expected), "{text}: {error}");
    }
}

#[test]
fn the_table_rows_key_takes_each_value() {
    check_key(
        |config| config.table_rows,
        &[
            ("table_rows = \"off\"\n", TableRows::Off),
            ("table_rows = \"zebra\"\n", TableRows::Zebra),
            ("table_rows = \"lines\"\n", TableRows::Lines),
            ("table_rows = \"indent\"\n", TableRows::Indent),
            ("table_rows = \"underline\"\n", TableRows::Underline),
        ],
        &["table_rows = true\n"],
    );
}

#[test]
fn the_render_errors_key_takes_each_value() {
    check_key(
        |config| config.render_errors,
        &[
            ("render_errors = \"inline\"\n", RenderErrors::Inline),
            ("render_errors = \"stderr\"\n", RenderErrors::Stderr),
            ("render_errors = \"both\"\n", RenderErrors::Both),
        ],
        &["render_errors = true\n"],
    );
    let empty = parse("", Path::new("/c"), &Environment::default()).unwrap();
    assert_eq!(empty.render_errors, None);
}

#[test]
fn the_hidden_characters_key_takes_each_value() {
    check_key(
        |config| config.hidden_characters,
        &[
            ("hidden_characters = \"mark\"\n", HiddenCharacters::Mark),
            ("hidden_characters = \"keep\"\n", HiddenCharacters::Keep),
        ],
        &["hidden_characters = true\n"],
    );
}

#[test]
fn the_bidi_key_takes_each_value() {
    check_key(
        |config| config.bidi,
        &[
            ("bidi = \"on\"\n", Bidi::On),
            ("bidi = \"off\"\n", Bidi::Off),
        ],
        &["bidi = 1\n"],
    );
}

fn no_options() -> Options {
    Options::default()
}

/// An environment with only the variables `vars`.
fn vars(vars: &[(&str, &str)]) -> Environment {
    Environment::read(|name| {
        let mut found = vars.iter().filter(|(var, _)| *var == name);
        found.next().map(|(_, value)| OsString::from(value))
    })
}

#[test]
fn a_setting_comes_from_the_flag_the_variable_the_file_or_the_default() {
    let flag = || Some(Setting::new(1, Origin::Flag("--n")));
    let variable = |warnings: &mut Vec<Diagnostic>| {
        warnings.push(Diagnostic::new(Code::Config, "read"));
        Some(Setting::new(2, Origin::Environment("N")))
    };
    let mut warnings = Vec::new();
    let chosen = resolve(flag(), variable, Some(3), 4, &mut warnings);
    assert_eq!(chosen, Setting::new(1, Origin::Flag("--n")));
    // The variable is read only without the flag, so it warns only then.
    assert!(warnings.is_empty(), "{warnings:?}");
    let chosen = resolve(None, variable, Some(3), 4, &mut warnings);
    assert_eq!(chosen, Setting::new(2, Origin::Environment("N")));
    assert_eq!(texts(&warnings), ["read"]);
    let chosen = resolve(None, unset, Some(3), 4, &mut warnings);
    assert_eq!(chosen, Setting::new(3, Origin::File));
    let chosen = resolve(None, unset, None, 4, &mut warnings);
    assert_eq!(chosen, Setting::new(4, Origin::Default));
    assert_eq!(texts(&warnings), ["read"]);
}

#[test]
fn a_variable_takes_the_names_and_the_aliases_of_the_values() {
    let read = |value: &str| {
        let env = vars(&[("KIRI_PAGING", value)]);
        let mut warnings = Vec::new();
        let chosen = variable::<Paging>(&env, Env::is("KIRI_PAGING"))(&mut warnings);
        (chosen, warnings)
    };
    let origin = Origin::Environment("KIRI_PAGING");
    for (value, paging) in [
        ("always", Paging::Always),
        ("auto", Paging::Auto),
        ("never", Paging::Never),
        ("1", Paging::Always),
        ("0", Paging::Never),
    ] {
        let chosen = Some(Setting::new(paging, origin));
        assert_eq!(read(value), (chosen, vec![]), "{value}");
    }
    // Empty is unset, and so is a variable that is not there.
    assert_eq!(read(""), (None, vec![]));
    let env = Environment::default();
    assert_eq!(
        variable::<Paging>(&env, Env::is("KIRI_PAGING"))(&mut vec![]),
        None
    );
    let warning = "KIRI_PAGING: `Auto` is not always, auto, never, 1 or 0; left out";
    assert_eq!(
        read("Auto"),
        (None, vec![Diagnostic::new(Code::Config, warning)])
    );
}

#[test]
fn each_value_has_one_name() {
    fn check<T: Named + std::fmt::Debug>() {
        assert_eq!(T::ALL.len(), T::NAMES.len());
        for &value in T::ALL {
            assert_eq!(T::named(value.name()), Some(value), "{value:?}");
        }
        assert_eq!(T::named("nothing"), None);
    }
    check::<Paging>();
    check::<SearchCase>();
    check::<Follow>();
    check::<FollowJump>();
    check::<FrontMatter>();
    check::<Headings>();
    check::<TableRows>();
    check::<RenderErrors>();
    check::<HiddenCharacters>();
    check::<Bidi>();
    check::<crate::term::Mode>();
    check::<bool>();
}

/// Fails unless the configuration file text of each of `valid` sets `field`
/// of the parsed configuration to its value, and each of `invalid` is an
/// error.
fn check_key<T: PartialEq + std::fmt::Debug + Copy>(
    field: fn(&Config) -> Option<T>,
    valid: &[(&str, T)],
    invalid: &[&str],
) {
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default());
    for &(text, expected) in valid {
        assert_eq!(field(&parsed(text).unwrap()), Some(expected), "{text}");
    }
    for text in invalid {
        assert!(parsed(text).is_err(), "{text}");
    }
}

/// Fails unless the variable `name` chooses `field` of the choices as
/// `values` say, before the configuration file's `file`, and leaves out
/// `wrong` with `warning`.
fn check_variable<T: Named + std::fmt::Debug>(
    field: fn(&Choices) -> &Setting<T>,
    name: &'static str,
    values: &[(&str, T)],
    file: Config,
    (wrong, warning): (&str, &str),
) {
    let choices =
        |value: &str, config: &Config| choose(&Options::default(), &vars(&[(name, value)]), config);
    for &(value, expected) in values {
        let chosen = choices(value, &file);
        let variable = Setting::new(expected, Origin::Environment(name));
        assert_eq!(field(&chosen), &variable, "{value}");
        assert!(chosen.warnings.is_empty(), "{value}: {:?}", chosen.warnings);
    }
    assert_eq!(field(&choices("", &file)).origin, Origin::File);
    let chosen = choices(wrong, &file);
    assert_eq!(field(&chosen).origin, Origin::File);
    assert_eq!(texts(&chosen.warnings), [warning]);
    let chosen = choices(wrong, &Config::default());
    assert_eq!(field(&chosen).origin, Origin::Default);
}

#[test]
fn kiri_paging_chooses_the_paging() {
    check_variable(
        |choices| &choices.paging,
        "KIRI_PAGING",
        &[
            ("always", Paging::Always),
            ("auto", Paging::Auto),
            ("never", Paging::Never),
            ("1", Paging::Always),
            ("0", Paging::Never),
        ],
        Config {
            paging: Some(Paging::Never),
            ..Config::default()
        },
        (
            "joo",
            "KIRI_PAGING: `joo` is not always, auto, never, 1 or 0; left out",
        ),
    );
}

#[test]
fn kiri_follow_chooses_following() {
    check_variable(
        |choices| &choices.follow,
        "KIRI_FOLLOW",
        &[
            ("on", Follow::On),
            ("off", Follow::Off),
            ("auto", Follow::Auto),
            ("1", Follow::On),
            ("0", Follow::Off),
        ],
        Config {
            follow: Some(Follow::Off),
            ..Config::default()
        },
        (
            "joo",
            "KIRI_FOLLOW: `joo` is not on, off, auto, 1 or 0; left out",
        ),
    );
}

#[test]
fn kiri_toc_chooses_whether_the_contents_bar_shows_at_the_start() {
    check_variable(
        |choices| &choices.toc,
        "KIRI_TOC",
        &[("auto", Toc::Auto), ("on", Toc::On), ("off", Toc::Off)],
        Config {
            toc: Some(Toc::Off),
            ..Config::default()
        },
        ("joo", "KIRI_TOC: `joo` is not auto, on or off; left out"),
    );
}

#[test]
fn toc_comes_from_the_flag_the_variable_the_file_or_the_default() {
    let file = Config {
        toc: Some(Toc::Off),
        ..Config::default()
    };
    let env = vars(&[("KIRI_TOC", "on")]);
    let by_flag = Options {
        toc: flag(Toc::Auto, "--toc"),
        ..Options::default()
    };
    let chosen = choose(&by_flag, &env, &file);
    assert_eq!(chosen.toc, Setting::new(Toc::Auto, Origin::Flag("--toc")));
    let chosen = choose(&Options::default(), &env, &file);
    assert_eq!(
        chosen.toc,
        Setting::new(Toc::On, Origin::Environment("KIRI_TOC"))
    );
    let chosen = choose(&Options::default(), &Environment::default(), &file);
    assert_eq!(chosen.toc, Setting::new(Toc::Off, Origin::File));
    let chosen = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    assert_eq!(chosen.toc, Setting::new(Toc::Auto, Origin::Default));
}

#[test]
fn the_toc_preview_key_takes_true_or_false_in_the_file_only() {
    check_key(
        |config| config.toc_preview,
        &[
            ("toc_preview = true\n", true),
            ("toc_preview = false\n", false),
        ],
        &["toc_preview = \"on\"\n"],
    );
}

#[test]
fn toc_preview_is_off_unless_the_file_says_otherwise_and_no_flag_or_variable_sets_it() {
    let choices = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    assert_eq!(choices.toc_preview, Setting::new(false, Origin::Default));
    let file = Config {
        toc_preview: Some(true),
        ..Config::default()
    };
    let choices = choose(&Options::default(), &Environment::default(), &file);
    assert_eq!(choices.toc_preview, Setting::new(true, Origin::File));
    // There is no variable for it, so one does not change the file's value.
    let env = vars(&[("KIRI_TOC_PREVIEW", "false")]);
    let choices = choose(&Options::default(), &env, &file);
    assert_eq!(choices.toc_preview, Setting::new(true, Origin::File));
    let entry = SETTINGS
        .iter()
        .find(|entry| entry.field == "toc_preview")
        .expect("the registry has toc_preview");
    assert_eq!((entry.flag, entry.env.name()), (None, None));
}

#[test]
fn kiri_follow_jump_chooses_where_auto_follow_jumps() {
    check_variable(
        |choices| &choices.follow_jump,
        "KIRI_FOLLOW_JUMP",
        &[
            ("first", FollowJump::First),
            ("last", FollowJump::Last),
            ("most", FollowJump::Most),
        ],
        Config {
            follow_jump: Some(FollowJump::Last),
            ..Config::default()
        },
        (
            "joo",
            "KIRI_FOLLOW_JUMP: `joo` is not first, last or most; left out",
        ),
    );
}

#[test]
fn kiri_mouse_chooses_whether_the_pager_takes_the_mouse() {
    check_variable(
        |choices| &choices.mouse,
        "KIRI_MOUSE",
        &[("on", true), ("off", false), ("1", true), ("0", false)],
        Config {
            mouse: Some(false),
            ..Config::default()
        },
        ("no", "KIRI_MOUSE: `no` is not on, off, 1 or 0; left out"),
    );
}

#[test]
fn the_sticky_header_key_takes_true_or_false_and_is_off_by_default() {
    check_key(
        |config| config.sticky_header,
        &[
            ("sticky_header = true\n", true),
            ("sticky_header = false\n", false),
        ],
        &["sticky_header = \"on\"\n"],
    );
    let choices = chosen("", &[], Options::default());
    assert_eq!(choices.sticky_header, Setting::new(false, Origin::Default));
}

#[test]
fn kiri_sticky_header_overrides_the_file() {
    check_variable(
        |choices| &choices.sticky_header,
        "KIRI_STICKY_HEADER",
        &[("on", true), ("off", false), ("1", true), ("0", false)],
        Config {
            sticky_header: Some(false),
            ..Config::default()
        },
        (
            "yes",
            "KIRI_STICKY_HEADER: `yes` is not on, off, 1 or 0; left out",
        ),
    );
}

#[test]
fn kiri_initial_load_chooses_how_the_pager_initially_loads_the_images() {
    check_variable(
        |choices| &choices.initial_load,
        "KIRI_INITIAL_LOAD",
        &[
            ("wait", InitialLoad::Wait),
            ("background", InitialLoad::Background),
        ],
        Config {
            initial_load: Some(InitialLoad::Wait),
            ..Config::default()
        },
        (
            "later",
            "KIRI_INITIAL_LOAD: `later` is not wait or background; left out",
        ),
    );
}

#[test]
fn kiri_passthrough_chooses_the_tmux_passthrough() {
    check_variable(
        |choices| &choices.passthrough,
        "KIRI_PASSTHROUGH",
        &[
            ("detect", Passthrough::Detect),
            ("none", Passthrough::None),
            ("tmux", Passthrough::Tmux),
        ],
        Config {
            passthrough: Some(Passthrough::None),
            ..Config::default()
        },
        (
            "always",
            "KIRI_PASSTHROUGH: `always` is not detect, none or tmux; left out",
        ),
    );
}

#[test]
fn kiri_front_matter_chooses_the_front_matter() {
    check_variable(
        |choices| &choices.front_matter,
        "KIRI_FRONT_MATTER",
        &[
            ("table", FrontMatter::Table),
            ("code", FrontMatter::Code),
            ("hide", FrontMatter::Hide),
            ("off", FrontMatter::Off),
        ],
        Config {
            front_matter: Some(FrontMatter::Hide),
            ..Config::default()
        },
        (
            "Code",
            "KIRI_FRONT_MATTER: `Code` is not table, code, hide or off; left out",
        ),
    );
}

#[test]
fn kiri_headings_chooses_how_headings_show() {
    check_variable(
        |choices| &choices.headings,
        "KIRI_HEADINGS",
        &[
            ("auto", Headings::Auto),
            ("sized", Headings::Sized),
            ("images", Headings::Images),
            ("plain", Headings::Plain),
        ],
        Config {
            headings: Some(Headings::Sized),
            ..Config::default()
        },
        (
            "big",
            "KIRI_HEADINGS: `big` is not auto, sized, images or plain; left out",
        ),
    );
}

#[test]
fn headings_are_auto_unless_told_otherwise() {
    let choices = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    let auto = Setting::new(Headings::Auto, Origin::Default);
    assert_eq!(choices.headings, auto);
    let options = Options {
        headings: flag(Headings::Plain, "--headings"),
        ..Options::default()
    };
    let env = vars(&[("KIRI_HEADINGS", "images")]);
    let config = Config {
        headings: Some(Headings::Sized),
        ..Config::default()
    };
    let choices = choose(&options, &env, &config);
    assert_eq!(Some(choices.headings.clone()), options.headings);
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.headings, Headings::Plain);
}

#[test]
fn kiri_table_rows_chooses_the_table_rows() {
    check_variable(
        |choices| &choices.table_rows,
        "KIRI_TABLE_ROWS",
        &[
            ("off", TableRows::Off),
            ("zebra", TableRows::Zebra),
            ("lines", TableRows::Lines),
            ("indent", TableRows::Indent),
            ("underline", TableRows::Underline),
        ],
        Config {
            table_rows: Some(TableRows::Lines),
            ..Config::default()
        },
        (
            "stripes",
            "KIRI_TABLE_ROWS: `stripes` is not off, zebra, lines, indent or underline; left out",
        ),
    );
}

#[test]
fn kiri_diagrams_turns_diagrams_on_or_off() {
    check_variable(
        |choices| &choices.diagrams,
        "KIRI_DIAGRAMS",
        &[("on", true), ("off", false), ("1", true), ("0", false)],
        Config {
            diagrams: DiagramsFile {
                enabled: Some(false),
                ..DiagramsFile::default()
            },
            ..Config::default()
        },
        (
            "yes",
            "KIRI_DIAGRAMS: `yes` is not on, off, 1 or 0; left out",
        ),
    );
}

#[test]
fn kiri_render_errors_chooses_where_render_errors_go() {
    check_variable(
        |choices| &choices.render_errors,
        "KIRI_RENDER_ERRORS",
        &[
            ("inline", RenderErrors::Inline),
            ("stderr", RenderErrors::Stderr),
            ("both", RenderErrors::Both),
        ],
        Config {
            render_errors: Some(RenderErrors::Stderr),
            ..Config::default()
        },
        (
            "never",
            "KIRI_RENDER_ERRORS: `never` is not inline, stderr or both; left out",
        ),
    );
}

#[test]
fn kiri_hidden_characters_chooses_how_hidden_characters_show() {
    check_variable(
        |choices| &choices.hidden_characters,
        "KIRI_HIDDEN_CHARACTERS",
        &[
            ("mark", HiddenCharacters::Mark),
            ("keep", HiddenCharacters::Keep),
        ],
        Config {
            hidden_characters: Some(HiddenCharacters::Keep),
            ..Config::default()
        },
        (
            "never",
            "KIRI_HIDDEN_CHARACTERS: `never` is not mark or keep; left out",
        ),
    );
}

#[test]
fn kiri_bidi_chooses_whether_direction_controls_turn_text() {
    check_variable(
        |choices| &choices.bidi,
        "KIRI_BIDI",
        &[
            ("on", Bidi::On),
            ("off", Bidi::Off),
            ("1", Bidi::On),
            ("0", Bidi::Off),
        ],
        Config {
            bidi: Some(Bidi::Off),
            ..Config::default()
        },
        (
            "never",
            "KIRI_BIDI: `never` is not on, off, 1 or 0; left out",
        ),
    );
}

#[test]
fn kiri_no_images_takes_a_switch_and_warns_about_any_other_value() {
    let choose = |value: &str, file: Option<ImageMode>| {
        let config = Config {
            images: file,
            ..Config::default()
        };
        let env = vars(&[("KIRI_NO_IMAGES", value)]);
        choose(&Options::default(), &env, &config)
    };
    let variable = Origin::Environment("KIRI_NO_IMAGES");
    // 1 and on turn images off, 0 and off turn them on, whatever the file
    // says.
    for value in ["1", "on"] {
        let choices = choose(value, Some(ImageMode::On));
        assert_eq!(
            choices.images,
            Setting::new(ImageMode::Off, variable),
            "{value}"
        );
        assert!(choices.warnings.is_empty(), "{value}");
    }
    for value in ["0", "off"] {
        let choices = choose(value, Some(ImageMode::Off));
        assert_eq!(
            choices.images,
            Setting::new(ImageMode::On, variable),
            "{value}"
        );
        assert!(choices.warnings.is_empty(), "{value}");
    }
    // Empty is unset.
    let choices = choose("", Some(ImageMode::Off));
    assert_eq!(choices.images, Setting::new(ImageMode::Off, Origin::File));
    assert!(choices.warnings.is_empty());
    assert_eq!(
        choose("", None).images,
        Setting::new(ImageMode::Auto, Origin::Default)
    );
    // Any other value is left out, with a warning.
    for value in ["yes", "false"] {
        let choices = choose(value, Some(ImageMode::Off));
        assert_eq!(
            choices.images,
            Setting::new(ImageMode::Off, Origin::File),
            "{value}"
        );
        let warning = format!("KIRI_NO_IMAGES: `{value}` is not auto, on, off, 1 or 0; left out");
        assert_eq!(texts(&choices.warnings), [warning], "{value}");
    }
    assert_eq!(choose("yes", None).images.origin, Origin::Default);
}

#[test]
fn the_settings_have_their_defaults() {
    let choices = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    let default = |value| Setting::new(value, Origin::Default);
    assert_eq!(choices.margins, default(true));
    assert_eq!(
        choices.images,
        Setting::new(ImageMode::Auto, Origin::Default)
    );
    assert_eq!(choices.paging, Setting::new(Paging::Auto, Origin::Default));
    let front_matter = Setting::new(FrontMatter::Table, Origin::Default);
    assert_eq!(choices.front_matter, front_matter);
    let table_rows = Setting::new(TableRows::Zebra, Origin::Default);
    assert_eq!(choices.table_rows, table_rows);
    assert_eq!(choices.diagrams, default(true));
    let render_errors = Setting::new(RenderErrors::Both, Origin::Default);
    assert_eq!(choices.render_errors, render_errors);
    let hidden = Setting::new(HiddenCharacters::Mark, Origin::Default);
    assert_eq!(choices.hidden_characters, hidden);
    assert_eq!(choices.bidi, Setting::new(Bidi::On, Origin::Default));
    assert!(choices.warnings.is_empty());
}

#[test]
fn the_flags_come_before_the_variables() {
    let env = vars(&[
        ("KIRI_NO_IMAGES", "0"),
        ("KIRI_PAGING", "joo"),
        ("KIRI_FRONT_MATTER", "code"),
        ("KIRI_TABLE_ROWS", "lines"),
        ("KIRI_DIAGRAMS", "on"),
        ("KIRI_RENDER_ERRORS", "stderr"),
        ("KIRI_HIDDEN_CHARACTERS", "mark"),
        ("KIRI_BIDI", "on"),
    ]);
    let options = Options {
        images: flag(ImageMode::Off, "--no-images"),
        paging: flag(Paging::Never, "-P"),
        front_matter: flag(FrontMatter::Hide, "--front-matter"),
        table_rows: flag(TableRows::Off, "--table-rows"),
        diagrams: flag(false, "--diagrams"),
        render_errors: flag(RenderErrors::Inline, "--render-errors"),
        hidden_characters: flag(HiddenCharacters::Keep, "--hidden-characters"),
        bidi: flag(Bidi::Off, "--bidi"),
        ..Options::default()
    };
    let choices = choose(&options, &env, &Config::default());
    assert_eq!(Some(choices.images), options.images);
    assert_eq!(Some(choices.paging), options.paging);
    assert_eq!(Some(choices.front_matter), options.front_matter);
    assert_eq!(Some(choices.table_rows), options.table_rows);
    assert_eq!(Some(choices.diagrams), options.diagrams);
    assert_eq!(Some(choices.render_errors), options.render_errors);
    assert_eq!(Some(choices.hidden_characters), options.hidden_characters);
    assert_eq!(Some(choices.bidi), options.bidi);
    // Without a word about the variable the flag stands in for.
    assert!(choices.warnings.is_empty(), "{:?}", choices.warnings);
    let options = Options {
        images: flag(ImageMode::On, "--images"),
        ..Options::default()
    };
    let choices = choose(
        &options,
        &vars(&[("KIRI_NO_IMAGES", "1")]),
        &Config::default(),
    );
    assert_eq!(Some(choices.images), options.images);
}

#[test]
fn the_settings_carry_the_values_of_the_choices() {
    let env = vars(&[("KIRI_PAGING", "joo"), ("KIRI_FRONT_MATTER", "joo")]);
    let config = Config {
        front_matter: Some(FrontMatter::Off),
        table_rows: Some(TableRows::Lines),
        diagrams: DiagramsFile {
            enabled: Some(false),
            ..DiagramsFile::default()
        },
        render_errors: Some(RenderErrors::Stderr),
        hidden_characters: Some(HiddenCharacters::Keep),
        bidi: Some(Bidi::Off),
        ..Config::default()
    };
    let (warnings, settings) = settings(&Options::default(), &env, &config);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    let settings = settings.unwrap();
    assert_eq!(settings.paging, Paging::Auto);
    assert_eq!(settings.front_matter, FrontMatter::Off);
    assert_eq!(settings.front_matter.style(), None);
    assert_eq!(FrontMatter::Code.style(), Some(FrontMatterStyle::Code));
    assert_eq!(settings.table_rows, TableRows::Lines);
    assert!(!settings.diagrams);
    assert_eq!(settings.render_errors, RenderErrors::Stderr);
    assert_eq!(settings.hidden_characters, HiddenCharacters::Keep);
    assert_eq!(settings.bidi, Bidi::Off);
}

#[test]
fn settings_take_the_built_in_theme_without_a_theme_file() {
    let env = env(None, Some("/nonexistent"));
    let settings = settings(&no_options(), &env, &Config::default()).1.unwrap();
    assert_eq!(settings.theme, Theme::default());
    assert_eq!(settings.paper, None);
    assert_eq!(settings.images, ImageMode::Auto);
}

#[test]
fn settings_keep_the_paper_and_its_theme() {
    let options = Options {
        theme: flag(PathBuf::from("dark"), "--dark"),
        ..no_options()
    };
    let settings = settings(&options, &env(None, None), &Config::default())
        .1
        .unwrap();
    assert_eq!(settings.theme, Theme::paper(Paper::Dark));
    assert_eq!(settings.paper, Some(Paper::Dark));
}

#[test]
fn the_paper_comes_from_a_paper_theme_chosen_at_any_level() {
    let (_scratch, mut env) = home_with_themes("paper-levels", &["mine"]);
    let paper = |env: &Environment, theme: Option<&str>, config: &Config| {
        let options = Options {
            theme: theme.and_then(|name| flag(PathBuf::from(name), "--theme")),
            ..no_options()
        };
        settings(&options, env, config).1.unwrap().paper
    };
    let none = Config::default();
    assert_eq!(paper(&env, Some("dark"), &none), Some(Paper::Dark));
    assert_eq!(paper(&env, None, &with_theme("light")), Some(Paper::Light));
    assert_eq!(paper(&env, None, &none), None);
    assert_eq!(paper(&env, Some("mine"), &none), None);
    env.variables.insert("KIRI_THEME", "dark".into());
    assert_eq!(paper(&env, None, &none), Some(Paper::Dark));
    env.variables.insert("KIRI_THEME", "mine".into());
    assert_eq!(paper(&env, None, &with_theme("dark")), None);
}

#[test]
fn no_margins_applies_to_whichever_theme_is_chosen() {
    for paper in [None, Some(Paper::Light)] {
        let options = Options {
            theme: paper.and_then(|_| flag(PathBuf::from("light"), "--light")),
            margins: flag(false, "--no-margins"),
            ..no_options()
        };
        let settings = settings(&options, &env(None, None), &Config::default())
            .1
            .unwrap();
        let theme = paper.map_or_else(Theme::default, Theme::paper);
        assert_eq!(settings.theme, theme.without_margins());
    }
}

#[test]
fn a_theme_file_that_does_not_load_is_an_error_naming_it() {
    let options = Options {
        theme: flag(PathBuf::from("/nonexistent/mine.toml"), "--theme"),
        ..no_options()
    };
    let error = settings(&options, &env(None, None), &Config::default())
        .1
        .unwrap_err();
    assert!(error.starts_with("/nonexistent/mine.toml: "), "{error}");
}

#[test]
fn the_theme_tells_where_it_comes_from() {
    let mut env = env(Some("/home/u"), None);
    let origin = |cli: Option<&str>, paper, env: &Environment, config: &Config| {
        theme_source(cli.map(Path::new), paper, env, config).origin
    };
    let config = with_theme("/c/t.toml");
    assert_eq!(
        origin(None, None, &env, &Config::default()),
        Origin::Default
    );
    assert_eq!(origin(None, None, &env, &config), Origin::File);
    env.variables.insert("KIRI_THEME", "env.toml".into());
    assert_eq!(
        origin(None, None, &env, &config),
        Origin::Environment("KIRI_THEME")
    );
    assert_eq!(
        origin(None, Some(Paper::Light), &env, &config),
        Origin::Flag("--light")
    );
    assert_eq!(
        origin(None, Some(Paper::Dark), &env, &config),
        Origin::Flag("--dark")
    );
    assert_eq!(
        origin(Some("cli.toml"), None, &env, &config),
        Origin::Flag("--theme")
    );
    assert_eq!(
        origin(None, None, &Environment::default(), &Config::default()),
        Origin::Default
    );
}

#[test]
fn the_choices_tell_where_they_come_from() {
    let options = Options {
        margins: flag(false, "--no-margins"),
        images: flag(ImageMode::Off, "--no-images"),
        ..no_options()
    };
    let choices = choose(&options, &env(None, None), &Config::default());
    assert_eq!(
        choices.margins,
        Setting::new(false, Origin::Flag("--no-margins"))
    );
    assert_eq!(
        choices.images,
        Setting::new(ImageMode::Off, Origin::Flag("--no-images"))
    );
    assert_eq!(
        choices.theme,
        Setting::new(ThemeSource::BuiltIn, Origin::Default)
    );
    let choices = choose(&no_options(), &env(None, None), &Config::default());
    assert_eq!(choices.margins, Setting::new(true, Origin::Default));
}

#[test]
fn settings_turn_images_off_as_the_environment_says() {
    let settings = settings(
        &no_options(),
        &vars(&[("KIRI_NO_IMAGES", "1")]),
        &Config::default(),
    )
    .1
    .unwrap();
    assert!(!settings.images.shown());
}

#[test]
fn a_wrong_value_in_the_file_names_the_values_it_takes() {
    let error = |text: &str| parse(text, Path::new("/c"), &Environment::default()).unwrap_err();
    let errors: Vec<String> = [
        "paging = \"sometimes\"\n",
        "paging = true\n",
        "paging = \"1\"\n",
        "search_case = \"ignore\"\n",
        "search_case = 1\n",
        "front_matter = \"list\"\n",
        "front_matter = false\n",
        "headings = \"big\"\n",
        "table_rows = \"stripes\"\n",
        "table_rows = [\"off\"]\n",
        "render_errors = \"never\"\n",
        "render_errors = { a = 1 }\n",
        "diagrams = \"off\"\n",
        "images = \"no\"\n",
        "[markdown]\nhtml = \"everything\"\n",
        "[markdown]\nhtml = true\n",
        "[markdown]\nhtml_tags = \"gone\"\n",
        "[markdown]\nhtml_tags = 1\n",
    ]
    .into_iter()
    .map(error)
    .collect();
    insta::assert_snapshot!(errors.join("---\n"));
}

#[test]
fn only_the_built_in_theme_is_marked_built_in() {
    assert!(load_theme(&ThemeSource::BuiltIn).unwrap().built_in);
    let paper = load_theme(&ThemeSource::Paper(Paper::Dark)).unwrap();
    assert!(!paper.built_in);
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/themes/opaque.toml");
    for source in [
        ThemeSource::File(file.clone()),
        ThemeSource::DefaultFile(file),
    ] {
        assert!(!load_theme(&source).unwrap().built_in);
    }
}

/// The general settings, which matter without the pager too, are on every
/// level: a flag, an environment variable and a key in the file. The
/// per-language diagram tables are not one value a flag or a variable can
/// take, so they are left as they are.
#[test]
fn a_general_setting_has_a_flag_a_variable_and_a_key() {
    let exempt = ["diagram_commands", "diagram_no_search"];
    let mut missing = Vec::new();
    for entry in SETTINGS
        .iter()
        .filter(|entry| entry.scope == Scope::General)
    {
        if exempt.contains(&entry.field) {
            continue;
        }
        let levels = [
            ("flag", entry.flag.is_some()),
            ("variable", entry.env.name().is_some()),
            ("key", entry.key.is_some()),
        ];
        for (level, has) in levels {
            if !has {
                missing.push(format!("{}: no {level}", entry.field));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

#[test]
fn each_flag_has_its_help_in_the_registry() {
    for entry in SETTINGS {
        if let Some(flag) = entry.flag {
            assert!(entry.help.is_some(), "{flag}");
            assert!(!help_text(flag).is_empty(), "{flag}");
        }
    }
}

#[test]
fn a_flag_and_a_variable_are_named_after_their_setting() {
    // The older names stay: `--no-images` and `KIRI_NO_IMAGES` say the
    // opposite of their setting.
    // `--diagram-panel` is shorter than its setting, so that `-h` keeps
    // its two columns.
    let short = [("diagram_background_panel", "--diagram-panel")];
    for entry in SETTINGS {
        let flag = format!("--{}", entry.field.replace('_', "-"));
        let flag = short
            .iter()
            .find(|(field, _)| *field == entry.field)
            .map_or(flag, |s| s.1.to_owned());
        if let Some(name) = entry.flag {
            assert_eq!(name, flag, "{}", entry.field);
        }
        let variable = format!("KIRI_{}", entry.field.to_uppercase());
        if let Some(name) = entry.env.name().filter(|_| entry.field != "images") {
            assert_eq!(name, variable, "{}", entry.field);
        }
    }
}

/// Parses `text`, a configuration file, and chooses with `env` and `flag`.
fn chosen(text: &str, env: &[(&str, &str)], options: Options) -> Choices {
    let config = parse(text, Path::new("/c"), &Environment::default()).unwrap();
    choose(&options, &vars(env), &config)
}

#[test]
fn the_width_comes_from_the_flag_the_variable_or_the_file() {
    let width = |value, origin| Setting::new(Some(value), origin);
    let file = "width = 70\n";
    let env = [("KIRI_WIDTH", "80")];
    let options = Options {
        width: flag(Some(90), "--width"),
        ..Options::default()
    };
    let origin = Origin::Environment("KIRI_WIDTH");
    assert_eq!(
        chosen(file, &env, options).width,
        width(90, Origin::Flag("--width"))
    );
    assert_eq!(
        chosen(file, &env, Options::default()).width,
        width(80, origin)
    );
    assert_eq!(
        chosen(file, &[], Options::default()).width,
        width(70, Origin::File)
    );
    let none = Setting::new(None, Origin::Default);
    assert_eq!(chosen("", &[], Options::default()).width, none);
    let wrong = chosen("", &[("KIRI_WIDTH", "wide")], Options::default());
    assert_eq!(wrong.width, none);
    assert_eq!(
        texts(&wrong.warnings),
        ["KIRI_WIDTH: `wide` is not a whole number of cells; left out"]
    );
}

#[test]
fn the_paging_key_of_the_file_chooses_the_paging() {
    let choices = chosen("paging = \"always\"\n", &[], Options::default());
    assert_eq!(choices.paging, Setting::new(Paging::Always, Origin::File));
}

#[test]
fn the_wide_setting_comes_from_the_flag_the_variable_or_the_file() {
    use crate::typeset::reading::page::Wide;

    let file = "wide = \"scroll\"\n";
    let wrap = Setting::new(Wide::Wrap, Origin::Default);
    assert_eq!(chosen("", &[], Options::default()).wide, wrap);
    let variable = Setting::new(Wide::Scroll, Origin::Environment("KIRI_WIDE"));
    let scroll_variable = chosen("", &[("KIRI_WIDE", "scroll")], Options::default());
    assert_eq!(scroll_variable.wide, variable);
    let scroll_file = chosen(file, &[], Options::default());
    assert_eq!(scroll_file.wide, Setting::new(Wide::Scroll, Origin::File));
    // The variable comes before the file, and the flag before the variable.
    let beaten = chosen(file, &[("KIRI_WIDE", "wrap")], Options::default());
    assert_eq!(
        beaten.wide,
        Setting::new(Wide::Wrap, Origin::Environment("KIRI_WIDE"))
    );
    let options = Options {
        wide: flag(Wide::Scroll, "--wide"),
        ..Options::default()
    };
    let flagged = chosen(file, &[("KIRI_WIDE", "wrap")], options);
    assert_eq!(
        flagged.wide,
        Setting::new(Wide::Scroll, Origin::Flag("--wide"))
    );
}

#[test]
fn the_mode_comes_from_the_flag_the_variable_or_the_file() {
    let file = "mode = \"ansi\"\n";
    let env = [("KIRI_MODE", "plain")];
    let options = Options {
        mode: flag(Mode::Kitty, "--mode"),
        ..Options::default()
    };
    let mode = |choices: Choices| (choices.mode.value, choices.mode.origin);
    assert_eq!(
        mode(chosen(file, &env, options)),
        (Mode::Kitty, Origin::Flag("--mode"))
    );
    let origin = Origin::Environment("KIRI_MODE");
    assert_eq!(
        mode(chosen(file, &env, Options::default())),
        (Mode::Plain, origin)
    );
    assert_eq!(
        mode(chosen(file, &[], Options::default())),
        (Mode::Ansi, Origin::File)
    );
    assert_eq!(
        mode(chosen("", &[], Options::default())),
        (Mode::Auto, Origin::Default)
    );
    let wrong = chosen("", &[("KIRI_MODE", "fancy")], Options::default());
    assert_eq!(
        texts(&wrong.warnings),
        ["KIRI_MODE: `fancy` is not auto, plain, ansi, kitty, sixel or blocks; left out"]
    );
}

#[test]
fn the_largest_image_comes_from_the_variable_or_the_file_within_1_to_100() {
    let size = |text, env: &[(&str, &str)]| chosen(text, env, Options::default()).max_image_size;
    assert_eq!(size("", &[]), Setting::new(Megabytes(10), Origin::Default));
    assert_eq!(
        size("max_image_size = 20\n", &[]),
        Setting::new(Megabytes(20), Origin::File)
    );
    let origin = Origin::Environment("KIRI_MAX_IMAGE_SIZE");
    let env = [("KIRI_MAX_IMAGE_SIZE", "30")];
    assert_eq!(
        size("max_image_size = 20\n", &env),
        Setting::new(Megabytes(30), origin)
    );
    let wrong = chosen("", &[("KIRI_MAX_IMAGE_SIZE", "500")], Options::default());
    assert_eq!(wrong.max_image_size.origin, Origin::Default);
    let warning = "KIRI_MAX_IMAGE_SIZE: `500` is not a whole number of MB from 1 to 100; left out";
    assert_eq!(texts(&wrong.warnings), [warning]);
    let error = parse(
        "max_image_size = 500\n",
        Path::new("/c"),
        &Environment::default(),
    );
    assert!(
        error
            .unwrap_err()
            .contains("give a whole number of MB from 1 to 100")
    );
}

/// How a setting of megabytes (`ImageMemory<BUDGET>`) is told, to check
/// `image_memory` and `image_budget` by one function.
struct MemorySetting<const BUDGET: bool> {
    name: &'static str,
    variable: &'static str,
    flag: &'static str,
    /// The default, a value for the file and the variable, and the flag's.
    values: [u64; 4],
    get: fn(&Choices) -> Setting<ImageMemory<BUDGET>>,
    flagged: fn(Option<Setting<ImageMemory<BUDGET>>>) -> Options,
}

fn check_a_memory_setting<const BUDGET: bool>(setting: MemorySetting<BUDGET>) {
    let MemorySetting {
        name,
        variable,
        flag: flag_name,
        values: [default, file_value, env_value, flag_value],
        get,
        flagged,
    } = setting;
    let memory = |text: &str, env: &[(&str, &str)], options| get(&chosen(text, env, options));
    let file = format!("{name} = {file_value}\n");
    assert_eq!(
        memory("", &[], Options::default()),
        Setting::new(ImageMemory(default), Origin::Default)
    );
    assert_eq!(
        memory(&file, &[], Options::default()),
        Setting::new(ImageMemory(file_value), Origin::File)
    );
    let env_text = env_value.to_string();
    let env = [(variable, env_text.as_str())];
    assert_eq!(
        memory(&file, &env, Options::default()),
        Setting::new(ImageMemory(env_value), Origin::Environment(variable))
    );
    let options = flagged(flag(ImageMemory(flag_value), flag_name));
    assert_eq!(
        memory(&file, &env, options),
        Setting::new(ImageMemory(flag_value), Origin::Flag(flag_name))
    );
    for megabytes in [16, 4000] {
        let text = format!("{name} = {megabytes}\n");
        let value = memory(&text, &[], Options::default()).value;
        assert_eq!(value, ImageMemory(megabytes), "{megabytes}");
    }
    let wrong = chosen("", &[(variable, "15")], Options::default());
    assert_eq!(get(&wrong).origin, Origin::Default);
    let warning = format!("{variable}: `15` is not a whole number of MB from 16 to 4000; left out");
    assert_eq!(texts(&wrong.warnings), [warning]);
    for wrong in ["15", "4001", "0", "-1", "1.5", "\"big\""] {
        let text = format!("{name} = {wrong}\n");
        let error = parse(&text, Path::new("/c"), &Environment::default()).unwrap_err();
        assert!(
            error.contains(&format!(
                "{name}: give a whole number of MB from 16 to 4000"
            )),
            "{wrong}: {error}"
        );
    }
}

#[test]
fn the_image_memory_and_budget_come_from_the_flag_the_variable_or_the_file_within_16_to_4000() {
    check_a_memory_setting(MemorySetting {
        name: "image_memory",
        variable: "KIRI_IMAGE_MEMORY",
        flag: "--image-memory",
        values: [128, 256, 512, 64],
        get: |choices| choices.image_memory.clone(),
        flagged: |image_memory| Options {
            image_memory,
            ..Options::default()
        },
    });
    check_a_memory_setting(MemorySetting {
        name: "image_budget",
        variable: "KIRI_IMAGE_BUDGET",
        flag: "--image-budget",
        values: [256, 512, 1000, 64],
        get: |choices| choices.image_budget.clone(),
        flagged: |image_budget| Options {
            image_budget,
            ..Options::default()
        },
    });
    // The budget is a setting of its own: the terminal's memory is left as
    // it is.
    let both = chosen("image_budget = 512\n", &[], Options::default());
    assert_eq!(both.image_memory.value, ImageMemory(128));
}

#[test]
fn the_help_of_the_memory_settings_says_their_range_and_default() {
    let range = ImageMemory::<false>::RANGE;
    let from_to = format!("From {} to {}", range.start(), range.end());
    for (flag, default) in [("--image-memory", 128), ("--image-budget", 256)] {
        let setting = SETTINGS.iter().find(|setting| setting.flag == Some(flag));
        let help = setting.and_then(|setting| setting.help).expect(flag);
        assert!(help.contains(&from_to), "{flag}: {help}");
        let default = format!("[default: {default}]");
        assert!(help.contains(&default), "{flag}: {help}");
    }
}

#[test]
fn the_image_memory_is_its_megabytes_of_a_million_bytes() {
    assert_eq!(ImageMemory::<false>(16).bytes(), 16_000_000);
    assert_eq!(ImageMemory::<false>(128).bytes(), 128_000_000);
    assert_eq!(ImageMemory::<false>(4000).bytes(), 4_000_000_000);
}

#[test]
fn the_zoom_is_a_factor_from_one_half_to_two_in_whole_percent() {
    let text = |text: &str| Zoom::from_text(text).map(|zoom| zoom.0);
    assert_eq!(text("0.5"), Some(50));
    assert_eq!(text("1"), Some(100));
    assert_eq!(text("1.25"), Some(125));
    assert_eq!(text("2"), Some(200));
    // Rounded to whole percent first, and then within the range.
    assert_eq!(text("0.496"), Some(50));
    assert_eq!(text("1.004"), Some(100));
    for wrong in ["0.49", "2.01", "0", "-1", "abc", "", "nan", "inf", "1,5"] {
        assert_eq!(text(wrong), None, "{wrong}");
    }
    assert_eq!(Zoom::expected(), "a number from 0.5 to 2");
}

#[test]
fn the_zoom_comes_from_the_flag_the_variable_or_the_file() {
    let zoom = |text: &str, env: &[(&str, &str)], options| chosen(text, env, options).zoom;
    assert_eq!(
        zoom("", &[], Options::default()),
        Setting::new(Zoom(100), Origin::Default)
    );
    // A TOML float or integer.
    for (written, percent) in [("1.5", 150), ("1", 100), ("2", 200), ("0.5", 50)] {
        let file = format!("zoom = {written}\n");
        assert_eq!(
            zoom(&file, &[], Options::default()),
            Setting::new(Zoom(percent), Origin::File),
            "{written}"
        );
    }
    let env = [("KIRI_ZOOM", "1.25")];
    assert_eq!(
        zoom("zoom = 2\n", &env, Options::default()).value,
        Zoom(125)
    );
    let flagged = Options {
        zoom: flag(Zoom(75), "--zoom"),
        ..Options::default()
    };
    assert_eq!(
        zoom("zoom = 2\n", &env, flagged),
        Setting::new(Zoom(75), Origin::Flag("--zoom"))
    );
    let wrong = chosen("", &[("KIRI_ZOOM", "3")], Options::default());
    assert_eq!(wrong.zoom.origin, Origin::Default);
    let warning = "KIRI_ZOOM: `3` is not a number from 0.5 to 2; left out";
    assert_eq!(texts(&wrong.warnings), [warning]);
    for wrong in ["0.1", "3", "\"big\""] {
        let error = parse(
            &format!("zoom = {wrong}\n"),
            Path::new("/c"),
            &Environment::default(),
        );
        let error = error.unwrap_err();
        assert!(
            error.contains("zoom: give a number from 0.5 to 2"),
            "{wrong}: {error}"
        );
    }
}

#[test]
fn the_margins_come_from_the_flag_the_variable_or_the_file() {
    let margins = |text, env: &[(&str, &str)], options| chosen(text, env, options).margins;
    let flagged = Options {
        margins: flag(false, "--no-margins"),
        ..Options::default()
    };
    let origin = Origin::Environment("KIRI_MARGINS");
    let env = [("KIRI_MARGINS", "off")];
    assert_eq!(
        margins("margins = true\n", &env, flagged),
        Setting::new(false, Origin::Flag("--no-margins"))
    );
    assert_eq!(
        margins("margins = true\n", &env, Options::default()),
        Setting::new(false, origin)
    );
    assert_eq!(
        margins("margins = false\n", &[], Options::default()),
        Setting::new(false, Origin::File)
    );
    assert_eq!(
        margins("", &[], Options::default()),
        Setting::new(true, Origin::Default)
    );
}

#[test]
fn the_diagram_timeout_and_panel_come_from_a_flag_or_a_variable() {
    let env = [
        ("KIRI_DIAGRAM_TIMEOUT", "2.5"),
        ("KIRI_DIAGRAM_BACKGROUND_PANEL", "off"),
    ];
    let file = "[diagrams]\ntimeout = 9\nbackground_panel = true\n";
    let choices = chosen(file, &env, Options::default());
    let timeout = Origin::Environment("KIRI_DIAGRAM_TIMEOUT");
    let panel = Origin::Environment("KIRI_DIAGRAM_BACKGROUND_PANEL");
    assert_eq!(
        choices.diagram_timeout,
        Setting::new(Duration::from_secs_f64(2.5), timeout)
    );
    assert_eq!(choices.diagram_background_panel, Setting::new(false, panel));
    let options = Options {
        diagram_timeout: flag(Duration::from_secs(4), "--diagram-timeout"),
        diagram_background_panel: flag(true, "--diagram-panel"),
        ..Options::default()
    };
    let choices = chosen(file, &env, options);
    assert_eq!(
        choices.diagram_timeout.origin,
        Origin::Flag("--diagram-timeout")
    );
    assert!(choices.diagram_background_panel.value);
    let wrong = chosen("", &[("KIRI_DIAGRAM_TIMEOUT", "-1")], Options::default());
    let warning = "KIRI_DIAGRAM_TIMEOUT: `-1` is not a positive number of seconds; left out";
    assert_eq!(texts(&wrong.warnings), [warning]);
}

#[test]
fn the_docs_name_every_variable_flag_and_key_of_the_settings() {
    let config = include_str!("../../docs/config.md");
    let options = include_str!("../../docs/options.md");
    let mut missing = Vec::new();
    for entry in SETTINGS {
        let variable = entry.env.name();
        if variable.is_some_and(|name| !config.contains(&format!("`{name}`"))) {
            missing.push(format!(
                "{}: the variable is not in docs/config.md",
                entry.field
            ));
        }
        let flag = |flag: &str| {
            options.contains(&format!("`{flag}")) || options.contains(&format!(", `{flag}"))
        };
        if entry.flag.is_some_and(|name| !flag(name)) {
            missing.push(format!(
                "{}: the flag is not in docs/options.md",
                entry.field
            ));
        }
        let key = entry.key.filter(|key| !key.contains('<'));
        let key = key.and_then(|key| key.rsplit('.').next());
        let listed = |key: &str| {
            config.contains(&format!("\n{key} = ")) || config.contains(&format!("`{key} = "))
        };
        if key.is_some_and(|key| !listed(key)) {
            missing.push(format!("{}: the key is not in docs/config.md", entry.field));
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

/// A home directory with the themes `names` in its themes directory, for
/// `theme_source` to look in.
fn home_with_themes(label: &str, names: &[&str]) -> (crate::testing::Scratch, Environment) {
    let scratch = crate::testing::Scratch::new(label);
    let themes = scratch.join(".config/kiri/themes");
    std::fs::create_dir_all(&themes).unwrap();
    for name in names {
        std::fs::write(themes.join(format!("{name}.toml")), "").unwrap();
    }
    let env = env(Some(scratch.to_str().unwrap()), None);
    (scratch, env)
}

#[test]
fn a_theme_name_is_a_file_in_the_themes_directory() {
    let (scratch, env) = home_with_themes("theme-name", &["mine"]);
    let path = scratch.join(".config/kiri/themes/mine.toml");
    let named = ThemeSource::Named {
        name: "mine".to_owned(),
        path,
    };
    let flag = |name: &str| {
        let options = Options {
            theme: flag(PathBuf::from(name), "--theme"),
            ..Options::default()
        };
        super::theme_source(&options, &env, &Config::default(), &disk())
    };
    assert_eq!(
        flag("mine"),
        Setting::new(named.clone(), Origin::Flag("--theme"))
    );
    // A separator or a .toml ending makes it a path, as before.
    let path = ThemeSource::File(PathBuf::from("./mine"));
    assert_eq!(flag("./mine").value, path);
    let path = ThemeSource::File(PathBuf::from("mine.toml"));
    assert_eq!(flag("mine.toml").value, path);
    // The variable and the file take names too.
    let mut with_variable = env.clone();
    with_variable.variables.insert("KIRI_THEME", "mine".into());
    let source = theme_source(None, None, &with_variable, &Config::default());
    assert_eq!(
        source,
        Setting::new(named.clone(), Origin::Environment("KIRI_THEME"))
    );
    let source = theme_source(None, None, &env, &with_theme("mine"));
    assert_eq!(source, Setting::new(named, Origin::File));
}

#[test]
fn light_and_dark_are_the_paper_themes_unless_a_file_has_the_name() {
    let (scratch, env) = home_with_themes("theme-paper-names", &[]);
    let name =
        |name: &str| theme_source(Some(Path::new(name)), None, &env, &Config::default()).value;
    assert_eq!(name("light"), ThemeSource::Paper(Paper::Light));
    assert_eq!(name("dark"), ThemeSource::Paper(Paper::Dark));
    let path = scratch.join(".config/kiri/themes/dark.toml");
    std::fs::write(&path, "").unwrap();
    assert_eq!(
        name("dark"),
        ThemeSource::Named {
            name: "dark".to_owned(),
            path
        }
    );
    assert_eq!(name("light"), ThemeSource::Paper(Paper::Light));
}

#[test]
fn an_unknown_theme_name_is_an_error_listing_the_names() {
    let (_scratch, env) = home_with_themes("theme-unknown", &["mine", "yours"]);
    let source = theme_source(Some(Path::new("minee")), None, &env, &Config::default()).value;
    let ThemeSource::Unknown { name, message } = &source else {
        panic!("{source:?}");
    };
    assert_eq!(name, "minee");
    assert_eq!(
        message,
        "theme `minee` is not one of the themes: dark, light, mine, yours \
         (for a file in this directory, write ./minee)"
    );
    assert_eq!(load_theme(&source), Err(message.clone()));
}

#[test]
fn a_theme_name_in_the_file_is_not_made_relative_to_the_file() {
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default()).unwrap();
    assert_eq!(
        parsed("theme = \"dark\"\n").theme,
        Some(PathBuf::from("dark"))
    );
    assert_eq!(
        parsed("theme = \"t.toml\"\n").theme,
        Some(PathBuf::from("/c/t.toml"))
    );
}

#[test]
fn the_colors_key_takes_16_256_gray_mono_or_truecolor() {
    check_key(
        |config| config.colors.flatten(),
        &[
            ("colors = \"16\"\n", Depth::C16),
            ("colors = \"256\"\n", Depth::C256),
            ("colors = \"truecolor\"\n", Depth::True),
            ("colors = \"gray\"\n", Depth::Gray),
            ("colors = \"grey\"\n", Depth::Gray),
            ("colors = \"mono\"\n", Depth::Mono),
        ],
        &["colors = \"24\"\n", "colors = 16\n"],
    );
}

#[test]
fn the_colour_depth_comes_from_the_flag_the_variable_or_the_file() {
    let colors = |value, origin| Setting::new(Some(value), origin);
    let file = "colors = \"16\"\n";
    let env = [("KIRI_COLORS", "256")];
    let options = Options {
        colors: flag(Some(Depth::True), "--colors"),
        ..Options::default()
    };
    assert_eq!(
        chosen(file, &env, options).colors,
        colors(Depth::True, Origin::Flag("--colors"))
    );
    assert_eq!(
        chosen(file, &env, Options::default()).colors,
        colors(Depth::C256, Origin::Environment("KIRI_COLORS"))
    );
    assert_eq!(
        chosen(file, &[], Options::default()).colors,
        colors(Depth::C16, Origin::File)
    );
    for (value, depth) in [
        ("gray", Depth::Gray),
        ("grey", Depth::Gray),
        ("mono", Depth::Mono),
    ] {
        let env = [("KIRI_COLORS", value)];
        assert_eq!(
            chosen("", &env, Options::default()).colors,
            colors(depth, Origin::Environment("KIRI_COLORS")),
            "{value}"
        );
        let options = Options {
            colors: flag(Some(depth), "--colors"),
            ..Options::default()
        };
        assert_eq!(
            chosen("", &[], options).colors,
            colors(depth, Origin::Flag("--colors"))
        );
    }
    // Unset, the terminal's answers decide.
    let none = Setting::new(None, Origin::Default);
    assert_eq!(chosen("", &[], Options::default()).colors, none);
    let wrong = chosen("", &[("KIRI_COLORS", "24")], Options::default());
    assert_eq!(wrong.colors, none);
    assert_eq!(
        texts(&wrong.warnings),
        ["KIRI_COLORS: `24` is not 16, 256, gray, mono or truecolor; left out"]
    );
}

#[test]
fn a_width_of_0_is_the_terminals_width_at_every_level() {
    // The flag is read by `main`, which asks `is_unset`; the tests in
    // tests/it/cli_config.rs run it.
    let width = |text: &str, env: &[(&str, &str)]| chosen(text, env, Options::default()).width;
    // The origin stays, so that `--doctor` says where the 0 came from.
    let none = |origin| Setting::new(None, origin);
    let origin = Origin::Environment("KIRI_WIDTH");
    assert_eq!(width("", &[("KIRI_WIDTH", "0")]), none(origin));
    assert_eq!(width("width = 0\n", &[]), none(Origin::File));
    // 0 in the file is a value, so a variable still beats it.
    assert_eq!(
        width("width = 0\n", &[("KIRI_WIDTH", "60")]).value,
        Some(60)
    );
}

#[test]
fn reading_mode_is_named_by_the_flag_the_variable_or_the_file_in_either_direction() {
    let named =
        |options: &Options, env: &Environment, config: &Config| reading_named(options, env, config);
    let none = (&no_options(), &vars(&[]), &Config::default());
    assert!(!named(none.0, none.1, none.2));
    let flag = Options {
        reading: Some(Setting::new(true, Origin::Flag("--reading"))),
        ..no_options()
    };
    assert!(named(&flag, none.1, none.2));
    let off = Options {
        reading: Some(Setting::new(false, Origin::Flag("--no-reading"))),
        ..no_options()
    };
    assert!(named(&off, none.1, none.2));
    assert!(named(none.0, &vars(&[("KIRI_READING", "1")]), none.2));
    assert!(named(none.0, &vars(&[("KIRI_READING", "0")]), none.2));
    let file = Config {
        reading: Some(true),
        ..Config::default()
    };
    assert!(named(none.0, none.1, &file));
}

#[test]
fn the_markdown_html_key_takes_github_or_all() {
    check_key(
        |config| config.markdown.html,
        &[
            ("[markdown]\nhtml = \"github\"\n", HtmlLevel::Github),
            ("[markdown]\nhtml = \"all\"\n", HtmlLevel::All),
        ],
        &[
            "[markdown]\nhtml = \"everything\"\n",
            "[markdown]\nhtml = true\n",
        ],
    );
    // Only the keys of the table are in it.
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default());
    assert!(parsed("[markdown]\nhtlm = \"all\"\n").is_err());
}

#[test]
fn the_html_level_is_githubs_unless_the_file_says_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    assert_eq!(
        choices.markdown_html,
        Setting::new(HtmlLevel::Github, Origin::Default)
    );
    let config = parse(
        "[markdown]\nhtml = \"all\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap();
    let choices = choose(&Options::default(), &env, &config);
    assert_eq!(
        choices.markdown_html,
        Setting::new(HtmlLevel::All, Origin::File)
    );
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.markdown_html, HtmlLevel::All);
}

#[test]
fn the_markdown_html_tags_key_takes_dim_or_hide() {
    check_key(
        |config| config.markdown.html_tags,
        &[
            ("[markdown]\nhtml_tags = \"dim\"\n", HtmlTags::Dim),
            ("[markdown]\nhtml_tags = \"hide\"\n", HtmlTags::Hide),
        ],
        &[
            "[markdown]\nhtml_tags = \"gone\"\n",
            "[markdown]\nhtml_tags = false\n",
        ],
    );
    // Both keys of the table at once.
    let config = parse(
        "[markdown]\nhtml = \"all\"\nhtml_tags = \"hide\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap();
    assert_eq!(config.markdown.html, Some(HtmlLevel::All));
    assert_eq!(config.markdown.html_tags, Some(HtmlTags::Hide));
}

#[test]
fn the_tags_with_no_effect_are_dim_unless_the_file_says_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    assert_eq!(
        choices.markdown_html_tags,
        Setting::new(HtmlTags::Dim, Origin::Default)
    );
    let config = parse(
        "[markdown]\nhtml_tags = \"hide\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap();
    let choices = choose(&Options::default(), &env, &config);
    assert_eq!(
        choices.markdown_html_tags,
        Setting::new(HtmlTags::Hide, Origin::File)
    );
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.markdown_html_tags, HtmlTags::Hide);
}

#[test]
fn the_pdf_links_key_takes_off_document_or_all() {
    check_key(
        |config| config.pdf.links,
        &[
            ("[pdf]\nlinks = \"off\"\n", LinkMarks::Off),
            ("[pdf]\nlinks = \"document\"\n", LinkMarks::Document),
            ("[pdf]\nlinks = \"all\"\n", LinkMarks::All),
        ],
        &["[pdf]\nlinks = \"frames\"\n", "[pdf]\nlinks = true\n"],
    );
    let parsed = |text| parse(text, Path::new("/c"), &Environment::default());
    assert!(parsed("[pdf]\nlnks = \"all\"\n").is_err());
}

#[test]
fn the_pdf_links_are_document_unless_the_file_or_a_flag_says_otherwise() {
    let env = Environment::default();
    let choices = choose(&Options::default(), &env, &Config::default());
    assert_eq!(
        choices.pdf_links,
        Setting::new(LinkMarks::Document, Origin::Default)
    );
    let config = parse(
        "[pdf]\nlinks = \"all\"\n",
        Path::new("/c"),
        &Environment::default(),
    )
    .unwrap();
    let choices = choose(&Options::default(), &env, &config);
    assert_eq!(
        choices.pdf_links,
        Setting::new(LinkMarks::All, Origin::File)
    );
    let options = Options {
        pdf_links: Some(Setting::new(LinkMarks::Off, Origin::Flag("--pdf-links"))),
        ..Options::default()
    };
    let choices = choose(&options, &env, &config);
    assert_eq!(choices.pdf_links.value, LinkMarks::Off);
    let settings = choices.with_theme(Theme::default());
    assert_eq!(settings.pdf_links, LinkMarks::Off);
}

#[test]
fn the_pdf_links_setting_has_a_flag_and_a_variable_and_changes_pixels() {
    let entry = SETTINGS
        .iter()
        .find(|entry| entry.field == "pdf_links")
        .unwrap();
    assert_eq!(entry.key, Some("pdf.links"));
    assert_eq!(entry.flag, Some("--pdf-links"));
    assert_eq!(entry.env.name(), Some("KIRI_PDF_LINKS"));
    assert_eq!(entry.scope, Scope::General);
    assert_eq!(entry.medium, Medium::Pixels);
}

#[test]
fn the_markdown_keys_are_file_only_and_change_the_document_in_both_media() {
    for field in ["markdown_html", "markdown_html_tags"] {
        let entry = SETTINGS.iter().find(|entry| entry.field == field).unwrap();
        assert_eq!(entry.scope, Scope::File, "{field}");
        assert_eq!(entry.medium, Medium::Both, "{field}");
        assert!(
            entry.flag.is_none() && entry.env.name().is_none(),
            "{field}"
        );
    }
}

#[test]
fn a_directory_named_theme_toml_is_not_the_built_in_theme() {
    let scratch = crate::testing::Scratch::new("theme-toml-directory");
    let directory = scratch.join(".config/kiri/theme.toml");
    std::fs::create_dir_all(&directory).unwrap();
    let env = env(Some(scratch.to_str().unwrap()), None);
    let resolved = resolve_for_run(&Options::default(), &env);
    let (error, fallback) = resolved.settings.expect_err("the directory is no theme");
    assert!(error.contains("theme.toml"), "{error}");
    assert_eq!(fallback.theme, Theme::default());
}

/// A reader over a few files in memory: `files` as (path, text) and the
/// directories `directories`, with nothing from the real disk.
fn memory<'a>(files: &'a [(&str, &str)], directories: &'a [&str]) -> Reader<'a> {
    let file = |path: &Path| files.iter().find(|(name, _)| Path::new(name) == path);
    let directory = |path: &Path| directories.iter().any(|name| Path::new(name) == path);
    Reader {
        read: Box::new(move |path| match file(path) {
            Some((_, text)) => Ok((*text).to_owned()),
            None if directory(path) => Err(std::io::Error::other("Is a directory")),
            None => Err(std::io::ErrorKind::NotFound.into()),
        }),
        is_file: Box::new(move |path| file(path).is_some()),
        exists: Box::new(move |path| file(path).is_some() || directory(path)),
        list: Box::new(move |path| {
            let inside = |name: &&(&str, &str)| Path::new(name.0).parent() == Some(path);
            Ok(files
                .iter()
                .filter(inside)
                .map(|(name, _)| PathBuf::from(name))
                .collect())
        }),
    }
}

#[test]
fn resolving_reads_the_file_and_the_theme_through_the_reader() {
    let env = env(Some("/h"), None);
    let files = [
        ("/h/.config/kiri/config.toml", "theme = \"mine\"\n"),
        ("/h/.config/kiri/themes/mine.toml", "max_width = 77\n"),
    ];
    let reader = memory(&files, &[]);
    let resolved = super::resolve_for_run(&Options::default(), &env, &reader);
    let settings = resolved.settings.map_err(|(error, _)| error).unwrap();
    assert!(!settings.theme.built_in);
    assert_eq!(settings.theme.max_width, 77);
}

#[test]
fn a_directory_named_theme_toml_in_the_reader_is_not_the_built_in_theme() {
    let env = env(Some("/h"), None);
    let reader = memory(&[], &["/h/.config/kiri/theme.toml"]);
    let resolved = super::resolve_for_run(&Options::default(), &env, &reader);
    let (error, _) = resolved.settings.expect_err("the directory is no theme");
    assert!(error.contains("/h/.config/kiri/theme.toml"), "{error}");
}

/// The theme file that `resolve_for_run` on `files` with `options` and `env`
/// names.
fn theme_path(options: &Options, env: &Environment, files: &[(&str, &str)]) -> Option<PathBuf> {
    let reader = memory(files, &[]);
    super::resolve_for_run(options, env, &reader).theme_path
}

#[test]
fn the_theme_file_is_the_path_the_theme_resolves_to() {
    let env = env(Some("/h"), None);
    let theme = |theme: &str| Options {
        theme: flag(PathBuf::from(theme), "--theme"),
        ..Options::default()
    };
    let path = |text: &str| Some(PathBuf::from(text));
    // A path, which need not be there for the resolving to name it.
    let given = theme("/t.toml");
    assert_eq!(theme_path(&given, &env, &[]), path("/t.toml"));
    assert_eq!(
        theme_path(&given, &env, &[("/t.toml", "")]),
        path("/t.toml")
    );
    // A name that is in the themes directory.
    let files = [("/h/.config/kiri/themes/mine.toml", "")];
    assert_eq!(
        theme_path(&theme("mine"), &env, &files),
        path("/h/.config/kiri/themes/mine.toml")
    );
    // `theme.toml` in the configuration directory, when it is there.
    let files = [("/h/.config/kiri/theme.toml", "")];
    assert_eq!(
        theme_path(&Options::default(), &env, &files),
        path("/h/.config/kiri/theme.toml")
    );
}

#[test]
fn a_theme_without_a_file_has_no_theme_file() {
    let env = env(Some("/h"), None);
    let theme = |theme: &str| Options {
        theme: flag(PathBuf::from(theme), "--theme"),
        ..Options::default()
    };
    assert_eq!(theme_path(&Options::default(), &env, &[]), None);
    assert_eq!(theme_path(&theme("dark"), &env, &[]), None);
    // A name that is no theme in the themes directory (yet).
    assert_eq!(theme_path(&theme("mine"), &env, &[]), None);
}

#[test]
fn the_theme_file_is_named_when_the_theme_does_not_load_and_when_the_file_does_not_read() {
    let env = env(Some("/h"), None);
    let options = Options {
        theme: flag(PathBuf::from("/t.toml"), "--theme"),
        ..Options::default()
    };
    // The theme does not parse.
    let files = [("/t.toml", "max_width = \"wide\"\n")];
    let resolved = super::resolve_for_run(&options, &env, &memory(&files, &[]));
    assert!(resolved.settings.is_err());
    assert_eq!(resolved.theme_path, Some(PathBuf::from("/t.toml")));
    // The configuration file does not read: the theme is the one the
    // options and the environment choose.
    let files = [("/h/.config/kiri/config.toml", "toc = \"sometimes\"\n")];
    let resolved = super::resolve_for_run(&options, &env, &memory(&files, &[]));
    assert!(resolved.settings.is_err());
    assert_eq!(resolved.theme_path, Some(PathBuf::from("/t.toml")));
    let files = [
        ("/h/.config/kiri/config.toml", "toc = \"sometimes\"\n"),
        ("/h/.config/kiri/theme.toml", ""),
    ];
    let resolved = super::resolve_for_run(&Options::default(), &env, &memory(&files, &[]));
    assert_eq!(
        resolved.theme_path,
        Some(PathBuf::from("/h/.config/kiri/theme.toml"))
    );
}

#[test]
fn an_unknown_theme_name_lists_the_themes_the_reader_lists() {
    let env = env(Some("/h"), None);
    let files = [("/h/.config/kiri/themes/mine.toml", "")];
    let reader = memory(&files, &[]);
    let options = Options {
        theme: flag(PathBuf::from("minee"), "--theme"),
        ..Options::default()
    };
    let source = super::theme_source(&options, &env, &Config::default(), &reader).value;
    let ThemeSource::Unknown { message, .. } = source else {
        panic!("{source:?}");
    };
    assert!(message.contains("dark, light, mine"), "{message}");
}

/// The default settings with `config` read, the theme the built-in one.
fn made_by(config: &Config) -> Settings {
    choose(&Options::default(), &Environment::default(), config).with_theme(Theme::default())
}

#[test]
fn settings_that_are_the_same_differ_in_no_key() {
    let config = Config::default();
    assert_eq!(made_by(&config).differences(&made_by(&config)), []);
}

#[test]
fn a_changed_setting_is_told_by_its_key_with_what_its_change_needs() {
    let before = made_by(&Config::default());
    let config = Config {
        paging: Some(Paging::Never),
        width: Some(Some(70)),
        toc: Some(Toc::Off),
        ..Config::default()
    };
    // In the order of the registry, whatever the order of the keys.
    assert_eq!(
        before.differences(&made_by(&config)),
        [
            SettingChange {
                key: "width",
                effect: SettingEffect::Layout
            },
            SettingChange {
                key: "paging",
                effect: SettingEffect::Restart
            },
            SettingChange {
                key: "toc",
                effect: SettingEffect::Restart
            },
        ]
    );
}

#[test]
fn a_key_in_a_table_is_told_with_its_table() {
    let before = made_by(&Config::default());
    let mut config = Config::default();
    config.diagrams.timeout = Some(Duration::from_secs(3));
    config.markdown.html = Some(HtmlLevel::All);
    let keys: Vec<_> = (before.differences(&made_by(&config)).into_iter())
        .map(|change| (change.key, change.effect))
        .collect();
    assert_eq!(
        keys,
        [
            ("diagrams.timeout", SettingEffect::Images),
            ("markdown.html", SettingEffect::Layout),
        ]
    );
}

#[test]
fn the_theme_the_commands_and_the_programs_not_looked_for_are_settings_too() {
    let before = made_by(&Config::default());
    let mut other = made_by(&Config::default());
    other.theme = Theme::paper(Paper::Dark);
    other.paper = Some(Paper::Dark);
    other
        .diagram_commands
        .insert("mermaid".to_owned(), vec!["mmdc".to_owned()]);
    other.diagram_no_search.insert("d2".to_owned());
    let keys: Vec<_> = (before.differences(&other).into_iter())
        .map(|change| change.key)
        .collect();
    assert_eq!(
        keys,
        [
            "theme",
            "diagrams.<language>.command",
            "diagrams.<language>.auto_detect",
        ]
    );
}

#[test]
fn a_paper_that_differs_is_a_change_of_the_theme_alone() {
    let before = made_by(&Config::default());
    let mut other = made_by(&Config::default());
    other.paper = Some(Paper::Light);
    let keys: Vec<_> = (before.differences(&other).into_iter())
        .map(|change| change.key)
        .collect();
    assert_eq!(keys, ["theme"]);
}

#[test]
fn margins_turned_off_is_a_change_of_margins_alone() {
    // The theme of the settings has its margins dropped when `margins` is
    // off: that is the change of `margins`, not of the theme chosen.
    let before = made_by(&Config::default());
    let config = Config {
        margins: Some(false),
        ..Config::default()
    };
    let keys: Vec<_> = (before.differences(&made_by(&config)).into_iter())
        .map(|change| change.key)
        .collect();
    assert_eq!(keys, ["margins"]);
}

#[test]
fn a_theme_that_changes_with_the_margins_off_on_both_sides_is_told() {
    let config = Config {
        margins: Some(false),
        ..Config::default()
    };
    let before = made_by(&config);
    let mut other = made_by(&config);
    other.theme = Theme::paper(Paper::Dark).without_margins();
    let keys: Vec<_> = (before.differences(&other).into_iter())
        .map(|change| change.key)
        .collect();
    assert_eq!(keys, ["theme"]);
}

#[test]
fn every_setting_that_is_resolved_by_hand_is_compared_by_hand() {
    // A setting added to `special` in the registry has to be compared in
    // `Settings::differences` too, or a change of it is never told.
    for field in super::registry::SPECIAL {
        let before = made_by(&Config::default());
        let mut other = made_by(&Config::default());
        match *field {
            "theme" => other.paper = Some(Paper::Dark),
            "diagram_commands" => {
                other
                    .diagram_commands
                    .insert("mermaid".to_owned(), vec!["mmdc".to_owned()]);
            }
            "diagram_no_search" => {
                other.diagram_no_search.insert("d2".to_owned());
            }
            _ => panic!("{field} is resolved by hand: compare it in `differences`, and here"),
        }
        let entry = SETTINGS.iter().find(|entry| entry.field == *field).unwrap();
        let keys: Vec<_> = (before.differences(&other).into_iter())
            .map(|change| change.key)
            .collect();
        assert_eq!(keys, [entry.key.unwrap()], "{field}");
    }
}

#[test]
fn a_spelling_names_its_value_but_is_not_its_name() {
    use crate::typeset::caps::Depth;
    assert_eq!(Depth::named("grey"), Some(Depth::Gray));
    assert_eq!(Depth::Gray.name(), "gray");
    assert!(!Depth::NAMES.contains(&"grey"));
}

/// Each of `values` is shown as text that `from_text` reads back as it.
fn reads_back<T: Value + std::fmt::Debug>(values: &[T]) {
    for value in values {
        assert_eq!(T::from_text(&value.shown()).as_ref(), Some(value));
    }
}

#[test]
fn a_value_is_shown_as_from_text_reads_it_back() {
    reads_back(Paging::ALL);
    reads_back(SearchCase::ALL);
    reads_back(Follow::ALL);
    reads_back(FollowJump::ALL);
    reads_back(Toc::ALL);
    reads_back(InitialLoad::ALL);
    reads_back(Depth::ALL);
    reads_back(Passthrough::ALL);
    reads_back(FrontMatter::ALL);
    reads_back(Headings::ALL);
    reads_back(TableRows::ALL);
    reads_back(RenderErrors::ALL);
    reads_back(HiddenCharacters::ALL);
    reads_back(Bidi::ALL);
    reads_back(crate::typeset::reading::page::Wide::ALL);
    reads_back(HtmlLevel::ALL);
    reads_back(HtmlTags::ALL);
    reads_back(Mode::ALL);
    reads_back(ImageMode::ALL);
    reads_back(&[true, false]);
    reads_back(&[0_u32, 3, u32::MAX]);
    reads_back(&[1_u16, 80, u16::MAX]);
    reads_back(&[Some(80_u16), Some(1)]);
    reads_back(&[Megabytes(1), Megabytes(10), Megabytes(100)]);
    reads_back(&[
        ImageMemory::<false>(16),
        ImageMemory::<false>(128),
        ImageMemory::<false>(4000),
    ]);
    reads_back(&[Zoom(50), Zoom(100), Zoom(105), Zoom(200)]);
    reads_back(&[Duration::from_secs(20), Duration::from_millis(2500)]);
    assert_eq!(Zoom(105).shown(), "1.05");
    assert_eq!(Zoom(50).shown(), "0.5");
    assert_eq!(Duration::from_millis(2500).shown(), "2.5");
    assert_eq!(None::<u16>.shown(), "terminal");
}

#[test]
fn the_rows_of_the_default_choices_are_the_doctor_values() {
    let choices = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    );
    let rows = choices.rows();
    let shown: Vec<(&str, &str, Option<&str>)> = rows
        .iter()
        .map(|row| {
            let key = row.entry.key.unwrap_or(row.entry.field);
            (key, row.value.as_str(), row.unit)
        })
        .collect();
    let expected = [
        ("mode", "auto", None),
        ("colors", "terminal", None),
        ("width", "terminal", None),
        ("max_image_size", "10", Some("MB")),
        ("image_memory", "128", Some("MB")),
        ("image_budget", "256", Some("MB")),
        ("max_worker_heap", "2048", Some("MB")),
        ("margins", "on", None),
        ("images", "auto", None),
        ("paging", "auto", None),
        ("search_case", "smart", None),
        ("background_offset", "on", None),
        ("follow", "off", None),
        ("follow_jump", "first", None),
        ("toc", "auto", None),
        ("toc_preview", "off", None),
        ("initial_load", "wait", None),
        ("passthrough", "detect", None),
        ("front_matter", "table", None),
        ("headings", "auto", None),
        ("table_rows", "zebra", None),
        ("render_errors", "both", None),
        ("hidden_characters", "mark", None),
        ("bidi", "on", None),
        ("mouse", "on", None),
        ("animation_plays", "3", None),
        ("reading", "on", None),
        ("wide", "wrap", None),
        ("zoom", "1", Some("×")),
        ("snap_to_rows", "off", None),
        ("sticky_header", "off", None),
        ("diagrams", "on", None),
        ("diagrams.timeout", "20", Some("s")),
        ("diagrams.background_panel", "on", None),
        ("markdown.html", "github", None),
        ("markdown.html_tags", "dim", None),
        ("pdf.links", "document", None),
    ];
    assert_eq!(shown, expected);
    assert!(rows.iter().all(|row| row.origin == Origin::Default));
}

#[test]
fn the_pager_settings_are_built_from_the_settings() {
    use crate::session::settings::PagerSettings;
    let config: Config = toml::from_str(
        "sticky_header = true\nfollow_jump = \"last\"\nfollow = \"auto\"\ntoc = \"off\"\n\
         search_case = \"literal\"\ntoc_preview = true\nbackground_offset = false\n",
    )
    .unwrap();
    let choices = choose(&Options::default(), &Environment::default(), &config);
    let settings = choices.with_theme(Theme::default());
    let wanted = PagerSettings {
        sticky_header: true,
        jump: FollowJump::Last,
        follow: Follow::Auto,
        sidebar: crate::session::sidebar::Visibility::Closed,
        toc_preview: true,
        background_offset: false,
        animation: crate::session::animation::Pacing::new(3),
        ..PagerSettings::new(SearchCase::Literal)
    };
    assert_eq!(settings.pager(), wanted);
}

#[test]
fn the_worker_s_heap_limit_is_its_own_by_default_and_read_in_mb() {
    let heap = |text: &str| chosen(text, &[], Options::default()).max_worker_heap;
    let default = heap("");
    assert_eq!(default.origin, Origin::Default);
    assert_eq!(default.value.bytes(), crate::load::worker::limits::HEAP);
    assert_eq!(
        heap("max_worker_heap = 4096\n").value.bytes(),
        4_096_000_000
    );
    for wrong in ["63", "65537", "2 GB", "-1"] {
        assert_eq!(WorkerHeap::from_text(wrong), None, "{wrong}");
    }
    reads_back(&[WorkerHeap(64), WorkerHeap(2048), WorkerHeap(65536)]);
}
