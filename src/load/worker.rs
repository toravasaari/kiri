//! kiri's worker: kiri started again as a child, `kiri --worker`, to do
//! work on a file that cannot be bounded before it is done, so that what
//! the work does to the process cannot harm the pager.
//!
//! The worker reads one request at a time on its standard input and writes
//! one answer to each on its standard output (`protocol.rs`). docs/pdf.md
//! tells how it is started and what it says.

pub mod limits;
pub mod protocol;
pub mod serve;
