//! The renderers a run draws with, and the threads that draw several diagrams
//! at once. Each language is drawn with its external command when it has one,
//! and otherwise with the renderer built into kiri.
//!
//! `Renderers` is what draws a language, and `render_in_parallel` draws
//! several diagrams at once on threads.
//!
//! The types for a request and its reply, and the renderers built in, are the
//! typesetting engine's (`src/typeset/diagrams/`); finding and running a
//! program is `src/diagrams/find.rs` and `src/diagrams/external.rs`.

use std::collections::BTreeMap;
#[cfg(test)]
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::base::lock::lock;
#[cfg(test)]
use crate::diagrams::find;
use crate::diagrams::{
    BuiltIn, Command, DiagramError, Drawn, External, ExternalSettings, Renderer, Request,
};
use crate::typeset::diagrams::renderer::render_one_by_one;

/// The renderers a run draws with: for each language, its external
/// command when it has one, and otherwise the renderer built into kiri.
/// An external command that fails does not fall back to the built-in
/// renderer, so the user sees that their choice did not work.
#[derive(Debug)]
pub struct Renderers {
    external: External,
}

impl Renderers {
    /// The built-in renderers, and `commands`, the external command for
    /// each language that has one, run as `settings` say.
    pub fn new(commands: BTreeMap<String, Command>, settings: ExternalSettings) -> Self {
        Renderers {
            external: External::new(commands, settings),
        }
    }

    /// The built-in renderers, and the external commands that `configured`
    /// gives or that `search` finds for the languages `no_search` does not
    /// have, run as `settings` say; see `find::choose`.
    #[cfg(test)]
    pub fn chosen(
        configured: &BTreeMap<String, Vec<String>>,
        no_search: &BTreeSet<String>,
        search: &find::Search,
        settings: ExternalSettings,
    ) -> Self {
        Self::new(find::commands(configured, no_search, search), settings)
    }

    /// Whether programs outside kiri draw any of `languages`.
    pub fn runs_programs_for<'a>(&self, languages: impl IntoIterator<Item = &'a str>) -> bool {
        (languages.into_iter()).any(|language| self.external.draws(language))
    }
}

impl Renderer for Renderers {
    fn draws(&self, language: &str) -> bool {
        self.external.draws(language) || BuiltIn.draws(language)
    }

    fn render(&self, request: &Request) -> Result<Drawn, DiagramError> {
        match self.external.draws(request.language) {
            true => self.external.render(request),
            false => BuiltIn.render(request),
        }
    }

    /// Several at once when an external command draws any of them: it
    /// spends most of its time starting up, as `mmdc` does a browser.
    fn render_all(
        &self,
        requests: &[Request],
        done: &(dyn Fn() + Sync),
    ) -> Vec<Result<Drawn, DiagramError>> {
        if (requests.iter()).any(|request| self.external.draws(request.language)) {
            render_in_parallel(self, requests, crate::load::runner::AT_ONCE, done)
        } else {
            // On this thread, whose stack is larger.
            render_one_by_one(self, requests, done)
        }
    }
}

/// `render_all` by `renderer`, drawing up to `at_once` diagrams at a time.
fn render_in_parallel<R: Renderer + Sync + ?Sized>(
    renderer: &R,
    requests: &[Request],
    at_once: usize,
    done: &(dyn Fn() + Sync),
) -> Vec<Result<Drawn, DiagramError>> {
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<Result<Drawn, DiagramError>>>> =
        requests.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..at_once.max(1).min(requests.len()) {
            // As large a stack as the main thread's, for a built-in
            // renderer among the external ones.
            let thread = std::thread::Builder::new().stack_size(8 << 20);
            let spawned = thread.spawn_scoped(scope, || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(request) = requests.get(i) else {
                        break;
                    };
                    let drawn = renderer.render(request);
                    *lock(&results[i]) = Some(drawn);
                    done();
                }
            });
            // A thread that does not start leaves its share to the others;
            // the last diagrams not drawn by any say so.
            if spawned.is_err() {
                break;
            }
        }
    });
    (results.into_iter())
        .map(|result| {
            let result = result.into_inner().unwrap_or_else(|e| e.into_inner());
            result.unwrap_or(Err(DiagramError::NotDrawn))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Condvar;
    use std::time::Duration;

    use super::*;
    use crate::load::runner::AT_ONCE;
    use crate::typeset::theme::Paper;

    #[test]
    fn a_configured_command_draws_in_place_of_the_built_in_renderer() {
        let commands = BTreeMap::from([(
            "mermaid".to_owned(),
            ["/bin/sh", "-c", "exit 4", "{input}", "{output}"]
                .map(String::from)
                .to_vec(),
        )]);
        let settings = || ExternalSettings::new(std::env::temp_dir());
        let renderers = Renderers::chosen(
            &commands,
            &BTreeSet::new(),
            &find::Search::default(),
            settings(),
        );
        assert!(renderers.draws("mermaid") && renderers.draws("Mermaid"));
        // It fails, and the built-in renderer does not step in.
        let drawn = renderers.render(&Request::new(
            "mermaid",
            "flowchart TD\n  A --> B\n",
            Paper::Light,
        ));
        let text = |drawn: Result<Drawn, DiagramError>| drawn.map_err(|error| error.to_string());
        assert_eq!(text(drawn), Err("sh exited with status 4".to_owned()));
        let request = Request::new("mermaid", "flowchart TD\n", Paper::Dark);
        let drawn = renderers.render_all(&[request], &|| {});
        let texts: Vec<_> = drawn.into_iter().map(text).collect();
        assert_eq!(texts, ["sh exited with status 4".to_owned()].map(Err));
        let none = Renderers::new(BTreeMap::new(), settings());
        assert_eq!(none.draws("mermaid"), cfg!(feature = "mermaid"));
        assert!(!none.draws("dot"));
    }

    /// The diagrams that a [`Meeting`] draws.
    #[derive(Default)]
    struct Count {
        now: usize,
        most: usize,
        /// Set once they have waited in vain to be [`AT_ONCE`].
        gave_up: bool,
    }

    /// Counts how many diagrams it draws at once: none is drawn before as
    /// many as may be drawn at once have been there together.
    #[derive(Default)]
    struct Meeting {
        count: Mutex<Count>,
        changed: Condvar,
    }

    impl Renderer for Meeting {
        fn draws(&self, _language: &str) -> bool {
            true
        }

        fn render(&self, request: &Request) -> Result<Drawn, DiagramError> {
            let mut count = lock(&self.count);
            let first = count.most < AT_ONCE;
            count.now += 1;
            count.most = count.most.max(count.now);
            self.changed.notify_all();
            let apart = |count: &mut Count| count.most < AT_ONCE && !count.gave_up;
            let (mut count, waited) = (self.changed)
                .wait_timeout_while(count, Duration::from_secs(10), apart)
                .unwrap();
            count.gave_up |= waited.timed_out();
            drop(count);
            // The first to meet stay a moment, for one too many to join them.
            if first {
                std::thread::sleep(Duration::from_millis(50));
            }
            lock(&self.count).now -= 1;
            match request.source {
                "bad" => Err(format!("{}: bad", request.language).into()),
                source => Ok(Drawn::svg(source, request.theme, None)),
            }
        }
    }

    #[test]
    fn draws_up_to_four_diagrams_at_once_and_keeps_their_order() {
        let sources: Vec<String> = (0..10).map(|n| n.to_string()).collect();
        let mut diagrams: Vec<Request> = sources
            .iter()
            .map(|source| Request::new("mermaid", source, Paper::Dark))
            .collect();
        diagrams[3].source = "bad";
        let meeting = Meeting::default();
        let done = AtomicUsize::new(0);
        let count = || {
            done.fetch_add(1, Ordering::SeqCst);
        };
        let drawn = render_in_parallel(&meeting, &diagrams, AT_ONCE, &count);
        let svgs: Vec<Result<String, DiagramError>> = (drawn.into_iter())
            .map(|drawn| drawn.map(|drawn| drawn.text()))
            .collect();
        let expected: Vec<Result<String, DiagramError>> = (0..10)
            .map(|n| match n {
                3 => Err("mermaid: bad".into()),
                n => Ok(n.to_string()),
            })
            .collect();
        assert_eq!(svgs, expected);
        // Four were there together, however slowly the threads started, and
        // never more.
        assert_eq!(lock(&meeting.count).most, AT_ONCE);
        assert_eq!(done.load(Ordering::SeqCst), 10);
        assert!(render_in_parallel(&meeting, &[], 4, &count).is_empty());
    }
}
