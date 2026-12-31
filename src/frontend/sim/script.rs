//! The script, [`Sim`], that a test writes and runs with the pager or with kiri.

use super::files::SimFiles;
use super::fixed_theme;
use super::platform::{Raise, SimPlatform};
use super::ran::{Ran, parse};
use super::terminal::Closing;
use super::terminal::SimTerminal;
use super::world::{Act, Disk, Mangle, SimRunner, Stored, World};
use crate::config::{Config, Environment, Options as Choices, Resolved, Settings};
use crate::frontend::Platform;
use crate::frontend::adjusted::Adjusted;
use crate::frontend::loads::PlatformFiles;
use crate::frontend::pager::close;
use crate::frontend::route::Context;
use crate::frontend::route::{Resolver, show_resolved};
use crate::frontend::{Asked, Screen, show_document, show_files};
use crate::images::{ImageError, ImageKey, Loads, Source, Stamps};
use crate::load::jobs::Job;
use crate::load::watch::SourceFiles;
use crate::load::worker::protocol::{Answer, write_answer};
use crate::pager::{Options, run};
use crate::session::plan::{self, Route};
use crate::session::settings::{Follow, FollowJump, PagerSettings, SearchCase};
use crate::session::sources::{Session, SourceFile};
use crate::term::testing::Recorded;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::Content;
use crate::typeset::images::page_text::PageText;
use crate::typeset::input::Input;
use crate::typeset::inputs::Inputs;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// A change to the settings that [`Sim::kiri`] runs with.
pub(super) type ChangeSettings = Box<dyn Fn(&mut Settings)>;

/// A script for the pager: the document, the terminal it runs on and what
/// happens while it does.
pub(crate) struct Sim {
    pub(super) columns: u16,
    pub(super) rows: u16,
    pub(super) caps: Capabilities,
    /// The recorded terminal that kiri probes, if one is named.
    pub(super) recorded: Option<Recorded>,
    /// Whether [`Sim::caps`] was called.
    pub(super) caps_given: bool,
    pub(super) follow: Follow,
    pub(super) jump: FollowJump,
    /// The file the pager shows, if it is a file.
    pub(super) shown: Option<String>,
    pub(super) disk: Disk,
    pub(super) script: Vec<(Duration, Act)>,
    pub(super) brings: Vec<(String, Duration, Result<Source, ImageError>)>,
    /// Whether `M` has a reading mode to turn on.
    pub(super) reading: bool,
    /// The images the start of loading what reading mode shows brings.
    pub(super) inline: Vec<(String, Duration, Source)>,
    /// The loads that kiri's route starts: for each url, what each load
    /// comes to, and after how long.
    pub(super) loads: Vec<(ImageKey, Duration, Result<Source, ImageError>)>,
    /// How long the measures of the images of these urls take; the others
    /// come at once.
    pub(super) measures: Vec<(String, Duration)>,
    /// The images of these urls measure well, from what the script brings
    /// for them, and fail to decode with the error: a good header over a
    /// broken body.
    pub(super) broken: Vec<(String, ImageError)>,
    /// Whether standard error is a terminal, which shows the progress line.
    pub(super) stderr_terminal: bool,
    /// What standard input holds, when it is not a terminal.
    pub(super) stdin: Option<Vec<u8>>,
    /// Whether standard output is a pipe and not a terminal.
    pub(super) piped: bool,
    /// Whether there is no terminal to read keys from.
    pub(super) keyless: bool,
    /// The signal that arrives, and when.
    pub(super) raising: Option<(i32, Raise)>,
    /// The script of the fake workers of a PDF, when it is not
    /// [`three_pages`].
    pub(super) worker: Option<String>,
    /// The scripts of the workers of the PDFs that have one of their own, by
    /// file.
    pub(super) workers_of: Vec<(PathBuf, String)>,
    /// The open's time on the clock, when it is not the handle's own.
    pub(super) open_within: Option<Duration>,
    /// When the opens of these files come, by the files' numbers, or never.
    pub(super) opens_at: Vec<(usize, Option<Duration>)>,
    /// Whether the waits for the opens are as long as the process's.
    pub(super) opens_on_the_clock: bool,
    /// When a progress line is due, when the script says.
    pub(super) progress_after: Option<Duration>,
    /// Whether the first slice of the outline of a lone PDF comes too late for
    /// the first view.
    pub(super) first_slice_late: bool,
    /// Whether the screen catches the signals and then does not open.
    pub(super) screen_fails: bool,
    /// What the test looks at as the screen closes.
    pub(super) closing: Option<Closing>,
    /// Whether the pages of a PDF are asked of its worker.
    pub(super) pages_by_worker: bool,
    /// How long a later slice of the outline of a PDF takes.
    pub(super) slices_take: Duration,
    /// What changes the settings that `kiri` runs with.
    pub(super) changes: Vec<ChangeSettings>,
    /// Why the settings file failed to load, when it did: kiri then runs
    /// with the settings without it, as the route is told.
    pub(super) settings_failure: Option<String>,
    /// Whether reading mode is named, on or off, as `--reading` and
    /// `--no-reading` do.
    pub(super) reading_named: bool,
    /// Whether reading mode is left at its default, which is on.
    pub(super) reading_default: bool,
    /// The input format the files are read as, as `--format` asks; by
    /// their names when `None`.
    pub(super) format: Option<Input>,
    /// The options and the environment that `kiri` resolves its settings
    /// from, through the platform, as the binary does; `None` to take the
    /// settings that `.settings` makes.
    pub(super) resolving: Option<(Choices, Environment)>,
    /// How long the terminal takes to answer a query for the cursor's
    /// position; `None` when it never answers.
    pub(super) answering: Option<Duration>,
    /// One query for the cursor's position, by its place from 0, whose
    /// answer goes wrong as this says.
    pub(super) mangled: Option<(usize, Mangle)>,
}

impl Sim {
    /// A script in a window of `columns` × `rows` cells, on a terminal
    /// that takes ANSI styling.
    pub(crate) fn new(columns: u16, rows: u16) -> Self {
        Self {
            columns,
            rows,
            caps: Capabilities::ansi(columns),
            recorded: None,
            caps_given: false,
            follow: Follow::Off,
            jump: FollowJump::First,
            shown: None,
            disk: Disk::default(),
            script: Vec::new(),
            brings: Vec::new(),
            reading: false,
            inline: Vec::new(),
            loads: Vec::new(),
            measures: Vec::new(),
            broken: Vec::new(),
            stderr_terminal: false,
            stdin: None,
            piped: false,
            keyless: false,
            raising: None,
            worker: None,
            workers_of: Vec::new(),
            open_within: None,
            opens_at: Vec::new(),
            opens_on_the_clock: false,
            progress_after: None,
            first_slice_late: false,
            screen_fails: false,
            closing: None,
            pages_by_worker: false,
            slices_take: Duration::ZERO,
            changes: Vec::new(),
            settings_failure: None,
            reading_named: false,
            reading_default: false,
            format: None,
            resolving: None,
            answering: Some(Duration::ZERO),
            mangled: None,
        }
    }

    /// On a terminal with `caps`.
    pub(crate) fn caps(mut self, caps: Capabilities) -> Self {
        self.caps = caps;
        self.caps_given = true;
        self
    }

    /// On a recorded terminal: kiri's probe gets that terminal's recorded
    /// answers and the capabilities are what `detect` makes of them, in
    /// [`Sim::kiri`] and [`Sim::report`]. [`Sim::caps`] does not apply then.
    pub(crate) fn terminal(mut self, recorded: Recorded) -> Self {
        self.recorded = Some(recorded);
        self
    }

    /// With the file `path` holding `text` from the start.
    pub(crate) fn file(self, path: &str, text: &str) -> Self {
        self.file_of(path, text.as_bytes())
    }

    /// With the file `path` holding `bytes` from the start, as an image
    /// file does.
    pub(crate) fn file_of(mut self, path: &str, bytes: &[u8]) -> Self {
        let stored = Stored {
            bytes: bytes.to_vec(),
            written: Duration::ZERO,
        };
        self.disk.files.insert(path.to_owned(), stored);
        self
    }

    /// With `path` holding `text` from the start, but not a regular file:
    /// a device or a pipe, such as `/dev/stdin`, which can be looked at and
    /// read.
    pub(crate) fn device(mut self, path: &str, text: &str) -> Self {
        self.disk.devices.insert(path.to_owned());
        self.file(path, text)
    }

    /// Shows the file `path`, which can be read again.
    pub(crate) fn show(mut self, path: &str) -> Self {
        self.shown = Some(path.to_owned());
        self
    }

    /// Follows the file as `follow` says, jumping to the change `jump`
    /// chooses.
    pub(crate) fn follow(mut self, follow: Follow, jump: FollowJump) -> Self {
        self.follow = follow;
        self.jump = jump;
        self
    }

    /// Has a reload start loading the image `key`, which comes `after`
    /// the reload as `image`.
    pub(crate) fn reload_brings(
        mut self,
        key: &str,
        after: Duration,
        image: Result<Source, ImageError>,
    ) -> Self {
        self.brings.push((key.to_owned(), after, image));
        self
    }

    /// Gives `M` a reading mode to turn on, laid out with the test
    /// fonts.
    pub(crate) fn reading(mut self) -> Self {
        self.reading = true;
        self
    }

    /// Has turning reading mode on start loading the image `key`, which
    /// comes `after` as `image`, as the pictures in the middle of text
    /// do.
    pub(crate) fn inline_brings(mut self, key: &str, after: Duration, image: Source) -> Self {
        self.inline.push((key.to_owned(), after, image));
        self
    }

    pub(super) fn at(mut self, ms: u64, act: Act) -> Self {
        self.script.push((Duration::from_millis(ms), act));
        self
    }

    /// Types `keys` `ms` milliseconds after the start.
    pub(crate) fn keys(self, ms: u64, keys: &str) -> Self {
        self.at(ms, Act::Keys(keys.as_bytes().to_vec()))
    }

    /// Writes `text` to the file `path`.
    pub(crate) fn write(self, ms: u64, path: &str, text: &str) -> Self {
        self.at(ms, Act::Write(path.to_owned(), text.to_owned()))
    }

    /// Writes `text` to the file `path`, which keeps its modification
    /// time, as a tool that sets the time back does; the file has to be
    /// there already.
    pub(crate) fn write_keeping_time(self, ms: u64, path: &str, text: &str) -> Self {
        self.at(ms, Act::WriteKeepingTime(path.to_owned(), text.to_owned()))
    }

    /// Removes the file `path`.
    pub(crate) fn remove(self, ms: u64, path: &str) -> Self {
        self.at(ms, Act::Remove(path.to_owned()))
    }

    /// Moves the file `from` over `to`.
    pub(crate) fn rename(self, ms: u64, from: &str, to: &str) -> Self {
        self.at(ms, Act::Rename(from.to_owned(), to.to_owned()))
    }

    /// Resizes the window.
    pub(crate) fn resize(self, ms: u64, columns: u16, rows: u16) -> Self {
        self.at(ms, Act::Resize(columns, rows))
    }

    /// Has the next load of the image at `url` that kiri's route starts
    /// come `after` it started, as `image`; one load for each call, in the
    /// order they start. A load the script says nothing of never comes,
    /// and a wait for it ends the test.
    pub(crate) fn loads(
        self,
        url: &str,
        after: Duration,
        image: Result<Source, ImageError>,
    ) -> Self {
        self.loads_key(ImageKey::from(url), after, image)
    }

    /// [`Sim::loads`] for the image with the key `key`, as a diagram, which
    /// has no address, is loaded by.
    pub(crate) fn loads_key(
        mut self,
        key: ImageKey,
        after: Duration,
        image: Result<Source, ImageError>,
    ) -> Self {
        self.loads.push((key, after, image));
        self
    }

    /// Has the next load of page `number` of the PDF at `width` pixels,
    /// the key the planner gives it, come `after` it started, as `image`.
    pub(crate) fn loads_page(
        self,
        number: usize,
        width: u32,
        after: Duration,
        image: Result<Source, ImageError>,
    ) -> Self {
        self.loads_page_of(0, (number, width), after, image)
    }

    /// [`Sim::loads_page`] for the PDF that is the document numbered
    /// `document`.
    pub(crate) fn loads_page_of(
        mut self,
        document: usize,
        (number, width): (usize, u32),
        after: Duration,
        image: Result<Source, ImageError>,
    ) -> Self {
        let key = ImageKey::Page {
            document,
            number,
            width,
        };
        self.loads.push((key, after, image));
        self
    }

    /// Has each measure of the image at `url` come `after` it started,
    /// rather than at once.
    pub(crate) fn measures(mut self, url: &str, after: Duration) -> Self {
        self.measures.push((url.to_owned(), after));
        self
    }

    /// The image at `url` measures as the load the script brings for it
    /// says, and its decode fails with `error`, as a file does that has a
    /// good header and a broken body. The load the script brings for it is
    /// taken by the decode.
    pub(crate) fn fails_to_decode(mut self, url: &str, error: ImageError) -> Self {
        self.broken.push((url.to_owned(), error));
        self
    }

    /// The workers of a PDF are `sh -c script` in place of kiri's own, which
    /// in a test is the test's program: each is given the open request on
    /// standard input and answers as the script says. Without this they
    /// open [`three_pages`].
    pub(crate) fn worker(mut self, script: &str) -> Self {
        self.worker = Some(script.to_owned());
        self
    }

    /// The workers of the PDF `file` are `script` instead of that of
    /// [`Sim::worker`], so that each document has its own.
    pub(crate) fn worker_of(mut self, file: &str, script: &str) -> Self {
        self.workers_of.push((file.into(), script.to_owned()));
        self
    }

    /// The pages of a PDF are asked of its worker, the script of
    /// [`Sim::worker`], rather than brought by [`Sim::loads_page`].
    pub(crate) fn pages_from_the_worker(mut self) -> Self {
        self.pages_by_worker = true;
        self
    }

    /// A slice of the outline of a PDF that the pager asks for, one after the
    /// first, comes `after` it was asked for, on the virtual clock: it is
    /// under way until then.
    pub(crate) fn slices_take(mut self, after: Duration) -> Self {
        self.slices_take = after;
        self
    }

    /// The open of a PDF may take `within` on the clock, as the handle's
    /// rules say, before its worker is given up.
    pub(crate) fn opens_within(mut self, within: Duration) -> Self {
        self.open_within = Some(within);
        self
    }

    /// The open of the PDF that is the file numbered `file`, from 0, among
    /// several comes `ms` milliseconds after the start on the virtual clock, or
    /// never. Without this it comes in the first wait, as long as its fake
    /// worker takes.
    pub(crate) fn opens_at(mut self, file: usize, ms: Option<u64>) -> Self {
        self.opens_at.push((file, ms.map(Duration::from_millis)));
        self
    }

    /// The opens of the PDFs among several files are waited for on the real
    /// clock, no longer than the process waits.
    pub(crate) fn opens_on_the_clock(mut self) -> Self {
        self.opens_on_the_clock = true;
        self
    }

    /// The first slice of the outline of a lone PDF comes too late for the
    /// first view, however soon its fake worker answers. Without this it comes
    /// in time, as long as the worker takes.
    pub(crate) fn first_slice_late(mut self) -> Self {
        self.first_slice_late = true;
        self
    }

    /// The pager's screen catches the signals and then cannot open, as when
    /// the terminal cannot be made raw.
    pub(crate) fn screen_fails(mut self) -> Self {
        self.screen_fails = true;
        self
    }

    /// Runs `starts` as the pager's screen starts to close, and `over` once
    /// what kiri does on the way is over. A signal that came while the pager
    /// showed ends the real kiri right then, so nothing done later counts.
    pub(crate) fn closing(
        mut self,
        starts: impl FnOnce() + 'static,
        over: impl FnOnce() + 'static,
    ) -> Self {
        self.closing = Some((Box::new(starts), Box::new(over)));
        self
    }

    /// Standard error is a terminal, so that the progress line of a wait
    /// shows there, and Space can skip it.
    pub(crate) fn stderr_terminal(mut self) -> Self {
        self.stderr_terminal = true;
        self
    }

    /// The progress line of a wait, for loads or for the opens of PDFs, is due
    /// once it has gone on for `delay`. Without this it is due at once for
    /// loads, on the virtual clock, and after kiri's own delay for opens.
    pub(crate) fn progress_after(mut self, delay: Duration) -> Self {
        self.progress_after = Some(delay);
        self
    }

    /// Standard input holding `text`; it is not a terminal.
    pub(crate) fn stdin(mut self, text: &str) -> Self {
        self.stdin = Some(text.as_bytes().to_vec());
        self
    }

    /// Standard input holds `bytes`, which need not be UTF-8, as a PDF does.
    pub(crate) fn stdin_bytes(mut self, bytes: &[u8]) -> Self {
        self.stdin = Some(bytes.to_vec());
        self
    }

    /// Standard output is a pipe, not a terminal. The caps stay as given:
    /// pass [`Sim::caps`] with plain ones for what `--mode auto` gets on a
    /// pipe.
    pub(crate) fn piped(mut self) -> Self {
        self.piped = true;
        self
    }

    /// Has the signal arrive, caught for real, at the moment `when` says.
    /// For a process of its own.
    pub(crate) fn raising(mut self, signal: i32, when: Raise) -> Self {
        self.raising = Some((signal, when));
        self
    }

    /// A terminal that answers a query after `delay`: for the cursor's
    /// position, for an image, which it holds, and for the size of its cells,
    /// where [`Sim::caps`] has one. By default it answers at once.
    pub(crate) fn answers_after(mut self, delay: Duration) -> Self {
        self.answering = Some(delay);
        self
    }

    /// A terminal whose answer to the query for the cursor's position
    /// `index`, counted from 0, never comes; the others come as usual.
    pub(crate) fn loses_answer(mut self, index: usize) -> Self {
        self.mangled = Some((index, Mangle::Lost));
        self
    }

    /// A terminal whose answer to the query for the cursor's position
    /// `index`, counted from 0, comes in two pieces: all but its last byte,
    /// and that byte `gap` later, as when a read cut it.
    pub(crate) fn cuts_answer(mut self, index: usize, gap: Duration) -> Self {
        self.mangled = Some((index, Mangle::Cut(gap)));
        self
    }

    /// A terminal that never answers a query.
    pub(crate) fn never_answers(mut self) -> Self {
        self.answering = None;
        self
    }

    /// No terminal to read keys from, as in the background.
    pub(crate) fn no_keys(mut self) -> Self {
        self.keyless = true;
        self
    }

    /// The settings, from the defaults with [`fixed_theme`], changed by
    /// `change`.
    pub(crate) fn settings(mut self, change: impl Fn(&mut Settings) + 'static) -> Self {
        self.changes.push(Box::new(change));
        self
    }

    /// The settings file failed to load with `message`, as the route is told
    /// when it cannot read the configuration: the other changes of
    /// [`Sim::settings`] are the settings without it.
    pub(crate) fn settings_fail(mut self, message: &str) -> Self {
        self.settings_failure = Some(message.to_owned());
        self
    }

    /// Leaves reading mode at the default that kiri has, as `kiri` does with
    /// no flag, variable or configuration file. The simulated frontend
    /// otherwise starts with it off.
    pub(crate) fn reading_by_default(mut self) -> Self {
        self.reading_default = true;
        self
    }

    /// Asks for reading mode by name, as `--reading` does: the setting is
    /// on and a terminal that cannot show it is told so.
    pub(crate) fn asks_reading(mut self) -> Self {
        self.reading_named = true;
        self.settings(|settings| settings.reading = true)
    }

    /// Asks for reading mode to be off by name, as `--no-reading` does.
    pub(crate) fn asks_no_reading(mut self) -> Self {
        self.reading_named = true;
        self.settings(|settings| settings.reading = false)
    }

    /// Resolves the settings of [`Sim::kiri`] from `options` and `env`, the
    /// configuration file and the theme on the simulated disk, as the binary
    /// does, and not from `.settings`.
    pub(crate) fn resolves(mut self, options: Choices, env: Environment) -> Self {
        self.resolving = Some((options, env));
        self
    }

    /// Reads the files as `format` says, as `--format` does.
    pub(crate) fn format(mut self, format: Input) -> Self {
        self.format = Some(format);
        self
    }

    /// Runs `with` on the files the real route gives its pager to read
    /// and open ([`PlatformFiles`]), on the simulated disk, with the
    /// capabilities of the terminal.
    pub(in crate::frontend) fn with_files<R>(
        self,
        with: impl FnOnce(&mut PlatformFiles, &Capabilities) -> R,
    ) -> R {
        let world = Rc::new(World::new(self.disk, self.columns, self.rows));
        world.pages_by_worker.set(self.pages_by_worker);
        let platform = SimPlatform::new(&world, self.caps.clone(), None);
        let settings = crate::config::choose(
            &Choices::default(),
            platform.environment(),
            &Config::default(),
        )
        .with_theme(fixed_theme());
        let adjusted = Adjusted::unadjusted(&settings);
        let context = Context::new(&platform, self.follow, false, &settings, adjusted);
        let mut files = PlatformFiles {
            context: &context,
            settings: &settings,
            adjusted,
            stamps: Stamps::default(),
            pdfs: &Default::default(),
            opening: Default::default(),
            opened: Default::default(),
            outline: Default::default(),
            texts: Default::default(),
        };
        with(&mut files, &self.caps)
    }

    /// Runs kiri on `files` (`-` for standard input) through the route, as
    /// `kiri <files>` does: [`plan::route`], then [`show_files`]. Its loads
    /// of images are the script's ([`Sim::loads`]): nothing reads the real
    /// disk or runs a program.
    pub(crate) fn kiri(self, files: &[&str]) -> Ran {
        self.go(files, None)
    }

    /// Shows `markdown` as a report that kiri writes itself, as
    /// `--doctor` does, through [`show_document`], with the settings and
    /// the script of [`Sim::kiri`].
    pub(crate) fn report(self, markdown: &str) -> Ran {
        self.go(&[], Some(parse(markdown)))
    }

    /// Fails the test that sets what only [`Sim::run`] takes, or two ways
    /// to the settings.
    fn check_for_kiri(&self) {
        assert!(
            self.brings.is_empty() && self.inline.is_empty(),
            ".reload_brings and .inline_brings are for Sim::run: \
         kiri's route takes its loads from .loads"
        );
        assert!(
            !(self.recorded.is_some() && self.caps_given),
            ".terminal and .caps both name the terminal: use one"
        );
        assert!(
            self.shown.is_none() && !self.reading,
            ".show and .reading are for Sim::run: kiri takes its files as \
             arguments and its route always has a reading mode"
        );
        assert!(
            self.resolving.is_none() || self.changes.is_empty(),
            ".resolves and .settings are two ways to the settings of Sim::kiri"
        );
        assert!(
            self.resolving.is_none() || matches!(self.follow, Follow::Off),
            ".resolves and .follow are two ways to the follow setting of Sim::kiri"
        );
        assert!(
            self.resolving.is_none() || !self.reading_default,
            ".resolves and .reading_by_default are two ways to the reading \
             setting of Sim::kiri"
        );
    }

    #[expect(clippy::too_many_lines)]
    pub(super) fn go(self, files: &[&str], report: Option<crate::typeset::model::Document>) -> Ran {
        self.check_for_kiri();
        let Sim {
            columns,
            rows,
            caps,
            recorded,
            follow,
            jump,
            disk,
            mut script,
            loads,
            measures,
            broken,
            stderr_terminal,
            stdin,
            piped,
            keyless,
            raising,
            worker,
            workers_of,
            open_within,
            opens_at,
            opens_on_the_clock,
            progress_after,
            first_slice_late,
            screen_fails,
            closing,
            pages_by_worker,
            slices_take,
            changes,
            settings_failure,
            reading_named,
            reading_default,
            format,
            resolving,
            answering,
            mangled,
            ..
        } = self;
        script.sort_by_key(|(at, _)| *at);
        let world = Rc::new(World::new(disk, columns, rows));
        world.answer_as(answering, caps.cell_pixels, mangled);
        world.pages_by_worker.set(pages_by_worker);
        world.slices_take.set(slices_take);
        for (key, after, image) in loads {
            world.will_load(key, after, image);
        }
        for (url, after) in measures {
            world.will_measure(&url, after);
        }
        for (url, error) in broken {
            world.will_fail_to_decode(&url, error);
        }
        let mut terminal = SimTerminal::new(Rc::clone(&world), script);
        terminal.closing = closing;
        let platform = SimPlatform {
            env: (resolving.as_ref()).map_or_else(Environment::default, |(_, env)| env.clone()),
            stdin: RefCell::new(stdin.clone()),
            piped,
            stderr_terminal,
            raising,
            recorded,
            worker: worker.unwrap_or_else(three_pages),
            workers_of,
            open_within,
            opens_at,
            opens_on_the_clock,
            progress_after,
            first_slice_late,
            screen_fails,
            ..SimPlatform::new(&world, caps, (!keyless).then_some(terminal))
        };
        // What `.settings` makes of the defaults, which it makes again when
        // the settings are resolved again, and which is then what it was.
        let settings = || {
            let env = platform.environment();
            let mut settings = crate::config::choose(&Choices::default(), env, &Config::default())
                .with_theme(fixed_theme());
            if !reading_default {
                settings.reading = false;
            }
            (settings.follow, settings.follow_jump) = (follow, jump);
            changes.iter().for_each(|change| change(&mut settings));
            settings
        };
        if let Some(document) = report {
            let settings = settings();
            let caps = platform.capabilities(
                settings.mode,
                settings.width,
                settings.passthrough,
                settings.colors,
            );
            let name = "kiri --report";
            let paging = settings.paging;
            let result = show_document(
                &platform,
                follow,
                reading_named,
                name,
                document,
                settings,
                paging,
                caps,
            );
            return world.ran(0, Some(result));
        }
        let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let route = plan::route(&paths, stdin.is_none());
        assert!(
            !matches!(route, Route::Missing | Route::RepeatedStdin),
            "the command line is wrong: {route:?}"
        );
        let asked = Asked {
            files: &paths,
            format,
            follow,
        };
        let result = match resolving {
            Some((options, _)) => show_files(&platform, &asked, route, &options),
            None => {
                let resolve = || Resolved {
                    warnings: Vec::new(),
                    settings: match &settings_failure {
                        Some(message) => Err((message.clone(), settings())),
                        None => Ok(settings()),
                    },
                    reading_named,
                    theme_path: None,
                };
                let resolver = Resolver::unwatched(&resolve);
                show_resolved(&platform, &asked, route, resolve(), Some(resolver))
            }
        };
        world.ran(0, Some(result))
    }

    /// Runs the pager through the script, and gives what it did.
    pub(crate) fn run(self) -> Ran {
        assert!(
            self.stdin.is_none()
                && !self.piped
                && !self.keyless
                && self.changes.is_empty()
                && self.settings_failure.is_none()
                && self.loads.is_empty()
                && self.measures.is_empty()
                && self.broken.is_empty()
                && !self.stderr_terminal,
            ".stdin, .piped, .no_keys and .settings are for Sim::kiri, as are \
             .loads and .stderr_terminal: run has its own terminal and settings"
        );
        let Sim {
            columns,
            rows,
            caps,
            shown,
            disk,
            mut script,
            brings,
            reading,
            inline,
            answering,
            mangled,
            ..
        } = self;
        script.sort_by_key(|(at, _)| *at);
        let world = Rc::new(World::new(disk, columns, rows));
        world.answer_as(answering, caps.cell_pixels, mangled);
        // What each image comes to, in the order it starts loading.
        let script_of =
            |key: &str, after, image| world.will_load(ImageKey::from(key), after, image);
        let brought: Vec<String> = brings.iter().map(|(key, ..)| key.clone()).collect();
        for (key, after, image) in brings {
            script_of(&key, after, image);
        }
        let inline_keys: Vec<String> = inline.iter().map(|(key, ..)| key.clone()).collect();
        for (key, after, image) in inline {
            script_of(&key, after, Ok(image));
        }
        let mut inputs = Inputs {
            theme: fixed_theme(),
            ..Inputs::new(caps.clone())
        };
        let document = match &shown {
            Some(path) => parse(&world.disk.borrow().read(path).expect("the file shown")),
            None => parse(""),
        };
        // How many times the document was read again, which the planner
        // asks for: the first reload makes what it brings wanted.
        let asked = Rc::new(Cell::new(0));
        let reloads = Rc::clone(&asked);
        let mut files = shown.as_ref().map(|_| SimFiles {
            world: Rc::clone(&world),
            asked: Rc::clone(&asked),
        });
        let terminal = SimTerminal::new(Rc::clone(&world), script);
        let options = Options {
            files: files.as_mut().map(|files| files as &mut dyn SourceFiles),
            pager: PagerSettings {
                follow: self.follow,
                jump: self.jump,
                ..PagerSettings::new(SearchCase::Smart)
            },
            reading: reading.then(|| Reading {
                pictures: Default::default(),
                glyphs: Default::default(),
                fonts: Rc::new(Fonts::fixture()),
                wide: Wide::Wrap,
                snap: false,
            }),
            planner: Some(planner(reloads, brought, inline_keys)),
            ..Options::new(SearchCase::Smart)
        };
        // A lone file gets its path from `read_from`. `came_from`, which
        // `session_of` in `pager.rs` calls for every file, a lone one too, is
        // left out: this run shows one document (the real route, `page_files`,
        // handles several), and the paths of several files are pinned by the
        // route's tests (`a_link_to_another_of_several_files_…`).
        let mut session = Session::new([shown.as_deref().unwrap_or("notes.md")]);
        if let Some(path) = &shown {
            let look = world.disk.borrow().look(path).ok();
            let (path, input) = (PathBuf::from(path), Input::Markdown);
            session.read_from(session.sources()[0].id(), SourceFile { path, input, look });
        }
        let runner = SimRunner {
            world: Rc::clone(&world),
        };
        let mut loads = Loads::with(Box::new(runner));
        let mut screen: Box<dyn Screen> = Box::new(terminal);
        run(
            Content::Document(&document),
            None,
            session,
            &mut inputs,
            options,
            &mut loads,
            &mut screen,
        )
        .expect("the simulated terminal does not fail");
        let platform = SimPlatform::new(&world, caps, None);
        close(&platform, screen, &mut loads, &Default::default());
        world.ran(asked.get(), None)
    }
}

/// The planner of a run: what a reload brings, once `reloads` counts one,
/// and the pictures in text that reading mode shows, `inline`, are what the
/// document wants. The pictures in text are drawn in it, as the real
/// planner says of them, so that they are never let go of.
fn planner<'a>(
    reloads: Rc<Cell<usize>>,
    brought: Vec<String>,
    inline: Vec<String>,
) -> crate::pager::Planner<'a> {
    Box::new(move |_, _, reading, _| {
        let brought = (reloads.get() > 0).then_some(&brought);
        let brought = brought.into_iter().flatten().map(|key| Job::file(key));
        let inline = reading.then_some(&inline).into_iter().flatten();
        let inline = inline.map(|key| Job {
            in_text: true,
            ..Job::file(key)
        });
        brought.chain(inline).collect()
    })
}

/// The script of a fake worker that answers any open with the pages of
/// `tests/fixtures/pdf/three-pages.pdf` and then waits for its input to end.
pub(crate) fn three_pages() -> String {
    opening(&[(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)])
}

/// The script of a fake worker that answers any open with pages of `sizes`
/// in points, has no outline, and then waits for its input to end.
pub(crate) fn opening(sizes: &[(f32, f32)]) -> String {
    format!("{}; {}", pages_answer(sizes), requests(NO_OUTLINE, ":"))
}

/// The shell command that answers a slice of an outline of no entries.
pub(crate) const NO_OUTLINE: &str = "printf 'OUTLINE 0 0 whole\\n'";

/// The shell loop that takes a fake worker's requests, after the answer to
/// its open, until its input ends: it does `outline` for a slice of the
/// outline, from the entry `$number`, and `page` for the page `$number`,
/// `$width` pixels wide. No page has a text.
pub(crate) fn requests(outline: &str, page: &str) -> String {
    requests_and_texts(outline, page, &text_answer(&[Some(PageText::default())]))
}

/// [`requests`] that do `text` for the texts of the pages from `$number` on, at
/// most `$width` of them.
pub(crate) fn requests_and_texts(outline: &str, page: &str, text: &str) -> String {
    format!(
        r#"while read -r request number width; do
             case $request in
               open) dd bs=1 count=$width of=/dev/null 2>/dev/null ;;
               outline) {outline} ;;
               page) {page} ;;
               text) {text} ;;
             esac
           done"#
    )
}

/// The shell command that answers a slice of an outline with `entries`, each
/// its level, `folded` or `open`, its page from 1 or `-`, and its title, and
/// then whether it is `whole` or there is `more`.
pub(crate) fn outline_answer(entries: &[&str], rest: &str) -> String {
    let lines: String = entries.iter().map(|entry| format!("{entry}\\n")).collect();
    let length: usize = entries.iter().map(|entry| entry.len() + 1).sum();
    format!(
        "printf 'OUTLINE {length} {} {rest}\\n{lines}'",
        entries.len()
    )
}

/// The shell command that answers a request for texts with those of `pages`,
/// `None` for a page whose text cannot be read.
pub(crate) fn text_answer(pages: &[Option<PageText>]) -> String {
    let mut bytes = Vec::new();
    write_answer(&mut bytes, &Answer::Text(pages.to_vec())).expect("a write to memory");
    let octal: String = bytes.iter().map(|byte| format!("\\{byte:03o}")).collect();
    format!("printf '{octal}'")
}

/// The shell command that answers a request for texts with that of the page
/// `$number` alone, of the texts of all pages, `pages`.
pub(crate) fn text_by_page(pages: &[Option<PageText>]) -> String {
    let arms: String = (pages.iter().enumerate())
        .map(|(at, page)| {
            format!(
                "{}) {} ;; ",
                at + 1,
                text_answer(std::slice::from_ref(page))
            )
        })
        .collect();
    format!("case $number in {arms}esac")
}

/// The shell command that writes the answer to an open of pages of `sizes`.
pub(crate) fn pages_answer(sizes: &[(f32, f32)]) -> String {
    let lines: String = (sizes.iter()).map(|(w, h)| format!("{w} {h}\\n")).collect();
    let length = lines.replace("\\n", "\n").len();
    format!("printf 'PAGES {length} {}\\n{lines}'", sizes.len())
}

/// The script of a fake worker that opens pages of `sizes` in points and
/// answers each page it is asked for with a black picture, after the shell
/// commands `note`, which have the page's number in `$number`.
pub(crate) fn drawing(sizes: &[(f32, f32)], note: &str) -> String {
    let page = format!(
        r#"{note}
           bytes=$((4*width))
           printf 'RGBA %d %d 1\n' $bytes $width
           head -c $bytes /dev/zero"#
    );
    format!("{}\n{}", pages_answer(sizes), requests(NO_OUTLINE, &page))
}

/// The shell command of [`drawing`] that writes, before page 1, 2 or 3, the
/// line of `notes` for it; an empty one writes nothing.
pub(crate) fn by_page([first, second, third]: [&str; 3]) -> String {
    format!(
        "case $number in 1) printf '{first}';; 2) printf '{second}';; 3) printf '{third}';; esac"
    )
}
