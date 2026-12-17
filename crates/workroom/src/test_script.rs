//! What the unit tests share: a program written to a file and run at once.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// A program at `path` that can be run at once: `body` behind `#!/bin/sh`, mode 0755. It is written by a child
/// process, as the sandbox's tests write theirs (`fence::bwrap`'s and `fence/tests/session.rs`'s `script`). A file this
/// process had open for writing can still be open in a child that another test's thread forked at that moment, and
/// running the file then fails with "Text file busy".
pub fn script(path: &Path, body: &str) {
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a shell");
    let mut input = writer.stdin.take().expect("its input");
    input
        .write_all(format!("#!/bin/sh\n{body}\n").as_bytes())
        .expect("written");
    drop(input);
    assert!(writer.wait().expect("ended").success(), "not written");
}
