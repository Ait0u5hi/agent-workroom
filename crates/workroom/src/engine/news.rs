//! What's new: the changes a person notices, written for them (`src/news.json`, newest first), and where things
//! they knew moved to. After an update, the first start tells what is new since the last one with one notice behind
//! the bell (`notices.rs`); the page lists every entry in its What's new window. A new install tells nothing: what is
//! there is all new to the person, and the first-run steps show it.

use super::*;

const NEWS: &str = include_str!("../news.json");

/// The entries, newest first. A file that does not read is a fault of the build, which the unit test below catches.
fn entries() -> Vec<Value> {
    serde_json::from_str::<Vec<Value>>(NEWS).unwrap_or_default()
}

impl Engine {
    /// GET /api/news: every entry, newest first.
    pub fn news_view(&self) -> R<Value> {
        Ok(json!({"entries": entries()}))
    }

    /// At start: the entries not told yet are told with one notice, then marked told. On a new install (no item,
    /// nothing told) they are only marked.
    pub(super) fn news_sync(&self) {
        let all = entries();
        let told: Vec<String> = self
            .db(|c| db::rows(c, "SELECT id FROM news_told", []))
            .unwrap_or_default()
            .iter()
            .filter_map(|r| r["id"].as_str().map(str::to_string))
            .collect();
        let fresh = told.is_empty()
            && self
                .db(|c| db::one(c, "SELECT COUNT(*) AS n FROM tasks", []))
                .ok()
                .flatten()
                .and_then(|r| r["n"].as_i64())
                == Some(0);
        let untold: Vec<&Value> = all
            .iter()
            .filter(|e| !told.iter().any(|t| Some(t.as_str()) == e["id"].as_str()))
            .collect();
        if untold.is_empty() {
            return;
        }
        if !fresh {
            let (title, body) = if untold.len() == 1 {
                (
                    format!("What's new: {}", untold[0]["title"].as_str().unwrap_or("")),
                    untold[0]["body"].as_str().unwrap_or("").to_string(),
                )
            } else {
                (
                    format!("What's new: {} changes since you last looked", untold.len()),
                    untold
                        .iter()
                        .filter_map(|e| e["title"].as_str())
                        .collect::<Vec<_>>()
                        .join(" · "),
                )
            };
            self.notice(notices::Notice {
                // The entries it tells of name it: told once, and a later set (even one that starts the same) is new.
                key: format!(
                    "news-{}",
                    untold
                        .iter()
                        .filter_map(|e| e["id"].as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                kind: "news",
                task_id: 0,
                room_id: 0,
                title,
                body,
            });
        }
        let _ = self.db(|c| {
            for e in &untold {
                db::exec(
                    c,
                    "INSERT OR IGNORE INTO news_told (id, ts) VALUES (?1, ?2)",
                    params![e["id"].as_str().unwrap_or(""), now()],
                )?;
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::entries;

    #[test]
    fn every_entry_has_an_id_a_date_a_title_and_words_newest_first() {
        let all = entries();
        assert!(!all.is_empty(), "news.json reads as a list");
        let mut ids = Vec::new();
        for e in &all {
            for key in ["id", "date", "title", "body", "open"] {
                assert!(e[key].is_string(), "{key} of {e}");
            }
            assert!(
                !e["title"].as_str().unwrap().is_empty() && !e["body"].as_str().unwrap().is_empty()
            );
            // The entry is told as a notice, whose words are cut past this length.
            assert!(
                e["body"].as_str().unwrap().len() <= crate::engine::notices::MAX_BODY,
                "{} is longer than a notice shows whole",
                e["id"]
            );
            assert!(e["moved"].as_array().is_some_and(|m| m
                .iter()
                .all(|x| x["was"].is_string() && x["now"].is_string())));
            ids.push(e["id"].as_str().unwrap().to_string());
        }
        let dates: Vec<&str> = all.iter().map(|e| e["date"].as_str().unwrap()).collect();
        assert!(
            dates.windows(2).all(|w| w[0] >= w[1]),
            "newest first: {dates:?}"
        );
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "each id once");
    }
}
