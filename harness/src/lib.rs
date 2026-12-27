//! Black-box test harness for draugr tutorials.
//!
//! A stage file describes scripted conversations with the learner's binary.
//! The harness holds no protocol logic: it sends and expects literal bytes.

mod quic;
mod runner;
mod spec;
mod tls;

pub use runner::{Failure, Runner};
pub use spec::{
    At, Between, Check, Part, Same, Stage, StageFile, Step, Test, TlsClient, TlsServer,
};
