//! The daily backup (`crate::backup`), made from the clock thread on a thread of its own, so a large database does
//! not hold up schedules. One `workroom.backup` entry says what was made and what older backup was removed, or why
//! none could be made (then it is tried again in an hour).

use super::*;
use crate::backup;

impl Engine {
    /// Make a backup when the last one is a day old (or there is none), unless `backup.keep` is 0.
    pub(super) fn backup_tick(self: &Arc<Self>, now: i64) {
        let keep = self.agents().backup_keep;
        if keep == 0 || self.backing_up.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut next = lock(&self.backup_next);
            if *next == 0 {
                // The first look after a start: from the newest backup there is.
                *next = backup::list(&self.home)
                    .last()
                    .map_or(now, |(t, _)| t + backup::EVERY_SECS);
            }
            if now < *next {
                return;
            }
            *next = now + backup::EVERY_SECS;
        }
        self.backing_up.store(true, Ordering::Relaxed);
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("backup".into())
            .spawn(move || {
                let settings_dir = crate::settings::file_path().and_then(|p| p.parent().map(Path::to_path_buf));
                match backup::make(&me.home, settings_dir.as_deref(), keep, now) {
                    Ok(made) => {
                        let _ = me.rec(
                            "workroom",
                            "workroom.backup",
                            "workroom",
                            json!({"name": made.name, "folder": me.home.join(backup::FOLDER).join(&made.name),
                                "bytes": made.bytes, "keep": keep, "removed": made.removed}),
                        );
                    }
                    Err(e) => {
                        eprintln!("workroom: the backup could not be made: {e}");
                        *lock(&me.backup_next) = now + backup::AGAIN_SECS;
                        let _ = me.rec("workroom", "workroom.backup", "workroom", json!({"error": e}));
                    }
                }
                me.backing_up.store(false, Ordering::Relaxed);
            });
    }
}
