//! The fence an agent runs behind. Here so far: the environment a child process starts with (`env`), when an agent may
//! be started with no fence at all (`none`), files in and out of an agent's work copy (`copy`), emptying a folder an
//! agent has written in (`remove`), and the system calls these need (`sys`). The sandbox itself comes next.

// One function, `sys::close_others_on_exec`, is allowed an `unsafe` block and says why; nothing else may have one.
#![deny(unsafe_code)]

pub mod copy;
pub mod env;
pub mod none;
pub mod remove;
pub mod sys;
