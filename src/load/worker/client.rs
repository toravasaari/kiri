//! The pager's side of the conversation with kiri's worker: a request
//! written and its answer read, within a time limit.
//!
//! It talks to the worker through the supervision of a living program in
//! `src/child.rs`.

use std::time::{Duration, Instant};

use super::protocol::{Answer, Request, complete, parse_answer};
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
    let expect = request.expect(tallest);
    match worker.send(&request.to_bytes(), limit) {
        Ok(()) | Err(Asked::Closed) => {}
        Err(other) => return Err(other),
    }
    loop {
        let whole = worker.answer(left(), |heard| complete(heard, expect))?;
        if let Some(answer) = parse_answer(&whole, expect).map_err(Asked::Refused)? {
            return Ok(answer);
        }
    }
}

#[cfg(test)]
mod tests;
