//! An MCP server that lets AI agents use a PlayStation Vita: deploy homebrew, screenshots, input, logs, crash dumps and
//! files.
//!
//! [`VitaServer`] implements the tools over any [`Backend`]; the `vita-mcp` binary serves it on stdio with [`Vitad`] (the
//! `vitad` daemon when it runs, otherwise the console directly). Tests use the simulated console of `vita-link`.
//!
//! Safety: the server never changes system files and has no argument that asks for it, never reads or changes account or
//! licence files, never deletes a folder with its contents, refuses a package or module that remounts the partitions of
//! the firmware, talks only to a console on a cable or in a private network, and leaves no input held down. It touches
//! the local file system only at the absolute paths of a call, and no hidden folder of the home folder. A kernel plugin,
//! which can do anything on the console, is sent only with `accept_findings`, and the answer names it.

mod backend;
mod call;
mod errors;
mod local;
mod server;
mod text;

pub use backend::{Backend, Vitad};
pub use call::Limits;
pub use server::VitaServer;
