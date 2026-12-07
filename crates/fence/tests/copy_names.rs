//! Which names come back from a work copy. Each case is one entry, really copied out into an empty host folder.

use fence::copy::{copy_out, folded, path_refusal, FORBIDDEN};
use std::path::{Path, PathBuf};

/// Path, whether it is a folder, and whether the host takes it.
const CASES: &[(&str, bool, bool)] = &[
    ("README.md", false, true),                    // plain file
    ("src/app/main.ts", false, true),              // plain nested file
    ("docs", true, true),                          // plain directory
    (".gitignore", false, true),                   // not git metadata that can run a command
    (".github/workflows/ci.yml", false, true),     // .github is not .git
    ("assets/.gitkeep", false, true),              // name only starts with .git
    ("sub/gitattributes", false, true),            // no leading dot
    ("notes/about.git.md", false, true),           // .git inside a longer name
    (".git/config", false, false),                 // git folder at the top
    (".git", true, false),                         // git folder at the top
    (".gitmodules", false, false),                 // submodule list
    (".gitattributes", false, false),              // can name a filter or diff driver
    (".lfsconfig", false, false),                  // LFS endpoint config
    ("sub/.git/config", false, false),             // nested repository config
    ("sub/.git", true, false),                     // nested repository folder
    ("sub/.git", false, false),                    // gitfile pointing at another git dir
    ("a/b/c/.git/hooks/pre-commit", false, false), // nested hook
    ("sub/.gitmodules", false, false),             // nested submodule list
    ("sub/.gitattributes", false, false),          // nested attributes
    ("sub/.lfsconfig", false, false),              // nested LFS config
    (".GIT/config", false, false),                 // upper case
    ("sub/.Git/config", false, false),             // mixed case, nested
    (".GitModules", false, false),                 // mixed case
    ("sub/.GITATTRIBUTES", false, false),          // upper case, nested
    (".LfsConfig", false, false),                  // mixed case
    (".git./config", false, false),                // trailing dot
    (".git /config", false, false),                // trailing space
    ("sub/.gitattributes.", false, false),         // trailing dot, nested
    (".gitmodules ", false, false),                // trailing space
    ("sub/.GIT. ./config", false, false),          // case plus trailing dots and spaces
];

/// The path up to and including its first part that is git metadata.
fn first_metadata_part(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let n = parts
        .iter()
        .position(|p| FORBIDDEN.contains(&folded(p).as_str()))?;
    Some(parts[..=n].join("/"))
}

fn fresh(base: &Path, name: &str) -> PathBuf {
    let dir = base.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn git_metadata_does_not_come_back_and_everything_else_does() {
    let base = std::env::temp_dir().join(format!("fence-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    for (n, (path, is_dir, taken)) in CASES.iter().enumerate() {
        let work = fresh(&base, &format!("{n}w"));
        let host = fresh(&base, &format!("{n}h"));
        let entry = work.join(path);
        if *is_dir {
            std::fs::create_dir_all(&entry).unwrap();
        } else {
            std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
            std::fs::write(&entry, "x\n").unwrap();
        }
        let (report, _) = copy_out(&work, &host, None, &Default::default(), None).unwrap();
        assert_eq!(host.join(path).exists(), *taken, "{path:?}");
        assert_eq!(path_refusal(path).is_none(), *taken, "{path:?}");
        let want: Vec<(String, String)> = match taken {
            true => vec![],
            false => {
                let part = first_metadata_part(path).expect("a metadata part");
                assert!(!host.join(&part).exists(), "{part:?}");
                vec![(part, "git metadata".into())]
            }
        };
        assert_eq!(report.left_out, want, "{path:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}
