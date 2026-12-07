//! The fence an agent runs behind. Here so far are two rules that need no sandbox to judge: which variables a child
//! process starts with (`env`), and when an agent may be started with no fence at all (`none`). The sandbox itself, and
//! the copying of files in and out of it, come next.

#![forbid(unsafe_code)]

pub mod env;
pub mod none;
