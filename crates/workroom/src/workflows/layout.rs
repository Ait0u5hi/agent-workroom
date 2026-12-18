//! The layout side file: where a person put each step's box, kept apart from the workflow itself.

use super::*;

// ------------------------------------------------------------------ the layout side file

/// Where a person put each step's box, by the step's id.
pub type Positions = BTreeMap<String, (f64, f64)>;

/// The farthest from the middle a box may be put.
const MAX_PLACE: f64 = 1_000_000.0;

pub fn layout_file(root: &Path, org: &str, id: &str) -> PathBuf {
    folder_of(root, org)
        .join(".layout")
        .join(format!("{id}.json"))
}

/// Positions out of a JSON value `{"step": {"x": 1, "y": 2}}`, for the steps of `w` only: a step the workflow
/// does not have is passed over. A place that is not two numbers within reach is refused.
pub fn positions_of(w: &Workflow, v: &Value) -> Result<Positions, String> {
    let map = v
        .as_object()
        .ok_or("positions is a map of step ids, each with x and y")?;
    let mut out = Positions::new();
    for (id, place) in map {
        if w.step(id).is_none() {
            continue;
        }
        let num = |k: &str| {
            place[k]
                .as_f64()
                .filter(|n| n.is_finite() && n.abs() <= MAX_PLACE)
        };
        match (num("x"), num("y")) {
            (Some(x), Some(y)) => {
                out.insert(id.clone(), (x, y));
            }
            _ => return Err(format!("the place of {id:?} needs x and y, two numbers")),
        }
    }
    Ok(out)
}

pub fn positions_json(p: &Positions) -> Value {
    Value::Object(
        p.iter()
            .map(|(id, (x, y))| (id.clone(), json!({"x": x, "y": y})))
            .collect(),
    )
}

/// The layout as its file says it: empty when there is no file. A file that is wrong gives no positions and the
/// reason; nothing else depends on it.
pub fn read_layout(root: &Path, org: &str, w: &Workflow) -> (Positions, Option<String>) {
    let file = layout_file(root, org, &w.id);
    let text = match std::fs::metadata(&file) {
        Err(_) => return (Positions::new(), None),
        Ok(m) if m.len() > MAX_TEXT as u64 => {
            return (Positions::new(), Some("the layout file is too long".into()))
        }
        Ok(_) => match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => return (Positions::new(), Some(format!("it cannot be read: {e}"))),
        },
    };
    let read = serde_json::from_str::<Value>(&text)
        .map_err(|e| format!("the layout file is not JSON: {e}"))
        .and_then(|v| {
            if v["schema"] != json!(1) {
                return Err("the layout file's schema is not 1".into());
            }
            positions_of(w, &v["positions"])
        });
    match read {
        Ok(p) => (p, None),
        Err(why) => (Positions::new(), Some(why)),
    }
}

pub fn write_layout(root: &Path, org: &str, id: &str, p: &Positions) -> Result<PathBuf, String> {
    let file = layout_file(root, org, id);
    let text = format!(
        "{:#}\n",
        json!({"schema": 1, "positions": positions_json(p)})
    );
    write_whole(&file, &text)?;
    Ok(file)
}
