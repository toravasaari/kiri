//! The pager's side of the conversation with kiri's worker: a request
//! written and its answer read, within a time limit.
//!
//! It talks to the worker through the supervision of a living program in
//! `src/child.rs`. `ask` does both halves at once; `tell` and `hear` do one
//! each, so that a caller can wait for an answer a slice at a time.

use std::time::{Duration, Instant};

use super::protocol::{Answer, Expect, Request, complete, parse_answer};
use crate::child::{Asked, Living};

/// The answer of `worker` to `request`, waiting at most `limit` in all for
/// the request to be taken and the answer to come. A page must be as wide
/// as asked and at most `tallest` pixels tall, and an answer of a kind this
/// kiri does not know is skipped. An answer the protocol does not allow is
/// [`Asked::Refused`] as soon as its header is in. A worker that ends
/// without answering is [`Asked::Closed`]; an answer it wrote before it
/// ended, such as its refusal of the protocol, is still read.
#[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/cli_worker.rs"))]
pub fn ask(
    worker: &mut Living,
    request: &Request,
    tallest: u32,
    limit: Duration,
) -> Result<Answer, Asked> {
    let deadline = Instant::now().checked_add(limit);
    let left = || deadline.map_or(limit, |end| end.saturating_duration_since(Instant::now()));
    tell(worker, &request.to_bytes(), limit)?;
    hear(worker, request.expect(tallest), left())
}

/// Writes `request`, as [`Request::to_bytes`] makes it, to `worker`,
/// waiting at most `limit` for it to be taken. A worker that has ended is
/// not an error here: an answer it wrote before it ended is still to be
/// heard.
pub fn tell(worker: &mut Living, request: &[u8], limit: Duration) -> Result<(), Asked> {
    match worker.send(request, limit) {
        Ok(()) | Err(Asked::Closed) => Ok(()),
        Err(other) => Err(other),
    }
}

/// The next answer of `worker` that this kiri knows, as `expect` allows,
/// waiting at most `limit` for it. After [`Asked::TimedOut`] it may be
/// called again: what has come of the answer stays.
pub fn hear(worker: &mut Living, expect: Expect, limit: Duration) -> Result<Answer, Asked> {
    let deadline = Instant::now().checked_add(limit);
    let left = || deadline.map_or(limit, |end| end.saturating_duration_since(Instant::now()));
    loop {
        let whole = worker.answer(left(), |heard| complete(heard, expect))?;
        if let Some(answer) = parse_answer(&whole, expect).map_err(Asked::Refused)? {
            return Ok(answer);
        }
    }
}

#[cfg(test)]
mod tests;
