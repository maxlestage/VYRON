//! Model Studio: a training run read from what it wrote — the
//! `trainer_state.json` of Hugging Face, the `metrics.csv` of Lightning, a
//! CSV or JSON Lines of metrics — drawn as curves, and what they say: a
//! loss that became NaN, a model that learns its examples by heart
//! (overfitting) and the step where it was best, a loss that climbs, one
//! that no longer moves.

use std::collections::BTreeMap;
use std::path::Path;

/// One curve: a metric over the steps.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// Its name (`loss`, `eval_loss`, `learning_rate`…).
    pub name: String,
    /// Step, value.
    pub points: Vec<(f64, f64)>,
}

impl Series {
    /// The last value.
    pub fn last(&self) -> Option<f64> {
        self.points.last().map(|p| p.1)
    }

    /// The lowest finite value, and its step.
    pub fn best(&self) -> Option<(f64, f64)> {
        self.points
            .iter()
            .filter(|p| p.1.is_finite())
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .copied()
    }
}

/// A run: its curves.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    /// The curves, losses first.
    pub series: Vec<Series>,
    /// What counts the steps (`step`, `epoch`…).
    pub axis: String,
}

impl Run {
    /// A curve by name.
    pub fn get(&self, name: &str) -> Option<&Series> {
        self.series.iter().find(|s| s.name == name)
    }

    /// The loss of training.
    pub fn train(&self) -> Option<&Series> {
        [
            "loss",
            "train_loss",
            "training_loss",
            "train/loss",
            "train_loss_step",
            "train_loss_epoch",
        ]
        .iter()
        .find_map(|n| self.get(n))
    }

    /// The loss of validation.
    pub fn eval(&self) -> Option<&Series> {
        [
            "eval_loss",
            "val_loss",
            "validation_loss",
            "valid_loss",
            "eval/loss",
            "val/loss",
            "test_loss",
        ]
        .iter()
        .find_map(|n| self.get(n))
    }
}

/// The columns that count steps, the best first.
const AXES: [&str; 6] = ["step", "global_step", "iteration", "iter", "epoch", "batch"];

/// Builds the curves from rows of named numbers.
fn from_rows(rows: Vec<BTreeMap<String, f64>>) -> Run {
    let axis = AXES
        .iter()
        .find(|a| rows.iter().any(|r| r.contains_key(**a)))
        .map(|a| (*a).to_owned());
    let mut series: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        let x = axis
            .as_ref()
            .and_then(|a| row.get(a))
            .copied()
            .unwrap_or(i as f64);
        for (k, v) in row {
            if Some(k) == axis.as_ref() || AXES.contains(&k.as_str()) {
                continue;
            }
            series.entry(k.clone()).or_default().push((x, *v));
        }
    }
    let mut series: Vec<Series> = series
        .into_iter()
        .filter(|(_, p)| !p.is_empty())
        .map(|(name, points)| Series { name, points })
        .collect();
    series.sort_by_key(|s| (!s.name.contains("loss"), s.name.clone()));
    Run {
        series,
        axis: axis.unwrap_or_else(|| "#".to_owned()),
    }
}

fn number(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "nan" => Some(f64::NAN),
            "inf" | "infinity" => Some(f64::INFINITY),
            "-inf" | "-infinity" => Some(f64::NEG_INFINITY),
            t => t.parse().ok(),
        },
        _ => None,
    }
}

fn row_of(o: &serde_json::Map<String, serde_json::Value>) -> BTreeMap<String, f64> {
    o.iter()
        .filter_map(|(k, v)| number(v).map(|n| (k.clone(), n)))
        .collect()
}

/// Whether objects follow each other with no comma between them, as in
/// JSON Lines, whatever ends the lines: in one JSON value, they never do.
fn one_per_line(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let mut closed = false;
    lines.any(|l| std::mem::replace(&mut closed, l.ends_with('}')) && l.starts_with('{'))
}

/// Reads a run from its text.
pub fn parse(text: &str, path: &Path) -> Result<Run, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // `NaN` and `Infinity` are written bare by Python's json.
    let fixed = text
        .replace(": NaN", ": \"nan\"")
        .replace(": Infinity", ": \"inf\"")
        .replace(": -Infinity", ": \"-inf\"");
    let rows: Vec<BTreeMap<String, f64>> = if ext == "csv" || ext == "tsv" {
        let table = vyron_core::csv::parse_csv(text, vyron_core::csv::separator(text));
        let Some((head, rows)) = table.split_first() else {
            return Err("empty".to_owned());
        };
        rows.iter()
            .map(|r| {
                head.iter()
                    .zip(r)
                    .filter_map(|(k, v)| {
                        let v = v.trim();
                        let n = match v.to_ascii_lowercase().as_str() {
                            "nan" => Some(f64::NAN),
                            "inf" => Some(f64::INFINITY),
                            _ => v.parse().ok(),
                        };
                        n.map(|n| (k.trim().to_owned(), n))
                    })
                    .collect()
            })
            .collect()
    } else if fixed.trim_start().starts_with('{') && !one_per_line(&fixed) {
        let v: serde_json::Value = serde_json::from_str(&fixed).map_err(|e| e.to_string())?;
        // trainer_state.json: its `log_history`.
        let list = v.get("log_history").and_then(|l| l.as_array());
        match (list, &v) {
            (Some(list), _) => list
                .iter()
                .filter_map(|e| e.as_object().map(row_of))
                .collect(),
            // JSON Lines with a single line so far.
            (None, serde_json::Value::Object(o)) if ext == "jsonl" || ext == "ndjson" => {
                vec![row_of(o)]
            }
            _ => return Err("no log_history".to_owned()),
        }
    } else {
        fixed
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|v| v.as_object().map(row_of))
            .collect()
    };
    let run = from_rows(rows);
    if run.series.is_empty() {
        return Err("no metric".to_owned());
    }
    Ok(run)
}

/// Reads a run from a file, or from the `trainer_state.json` of the last
/// checkpoint of a folder.
pub fn read(path: &Path) -> Result<Run, String> {
    let file = if path.is_dir() {
        find_state(path).ok_or("no trainer_state.json")?
    } else {
        path.to_path_buf()
    };
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    parse(&text, &file)
}

/// The `trainer_state.json` of a folder, or of its last checkpoint.
fn find_state(dir: &Path) -> Option<std::path::PathBuf> {
    let here = dir.join("trainer_state.json");
    if here.is_file() {
        return Some(here);
    }
    let mut checkpoints: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let n = name.strip_prefix("checkpoint-")?.parse().ok()?;
            Some((n, e.path().join("trainer_state.json")))
        })
        .filter(|(_, p)| p.is_file())
        .collect();
    checkpoints.sort();
    checkpoints.pop().map(|(_, p)| p)
}

/// Whether a file may be the metrics of a run, from its name.
pub fn is_run(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name == "trainer_state.json"
        || name.contains("metrics")
        || name.contains("log_history")
        || ((name.contains("log") || name.contains("history") || name.contains("progress"))
            && (name.ends_with(".csv") || name.ends_with(".jsonl")))
}

/// What the curves say.
#[derive(Debug, Clone, PartialEq)]
pub enum Finding {
    /// A metric became NaN: the training broke at this step.
    NotANumber {
        /// The metric.
        series: String,
        /// The first step.
        step: f64,
    },
    /// A metric became infinite: the training broke at this step.
    Infinite {
        /// The metric.
        series: String,
        /// The first step.
        step: f64,
    },
    /// The validation loss rose again while the training one fell: past
    /// its best step, the model learns its examples by heart.
    Overfitting {
        /// The step of the best validation loss.
        best_step: f64,
        /// That loss.
        best: f64,
        /// The last.
        last: f64,
    },
    /// The training loss climbs: a learning rate too high, most often.
    Diverging {
        /// From, to.
        from: f64,
        /// To.
        to: f64,
    },
    /// The training loss no longer moves over the last quarter.
    Plateau {
        /// Its value.
        value: f64,
    },
    /// The losses fall: all is well.
    Learning {
        /// The first training loss.
        from: f64,
        /// The last.
        to: f64,
    },
}

/// The mean of a slice of values.
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

/// Reads the curves.
pub fn diagnose(run: &Run) -> Vec<Finding> {
    let mut out = Vec::new();
    for s in &run.series {
        if let Some(p) = s.points.iter().find(|p| !p.1.is_finite()) {
            let (series, step) = (s.name.clone(), p.0);
            out.push(if p.1.is_nan() {
                Finding::NotANumber { series, step }
            } else {
                Finding::Infinite { series, step }
            });
        }
    }
    if let Some(eval) = run.eval()
        && eval.points.len() >= 3
        && let Some((best_step, best)) = eval.best()
        && let Some(last) = eval.last()
        && last.is_finite()
        && last > best * 1.05
        && eval.points.last().is_some_and(|p| p.0 > best_step)
    {
        // The training loss still falling after the best step.
        let train_falls = run.train().is_none_or(|t| {
            let after: Vec<f64> = t
                .points
                .iter()
                .filter(|p| p.0 >= best_step && p.1.is_finite())
                .map(|p| p.1)
                .collect();
            after.len() < 2 || after.last() <= after.first()
        });
        if train_falls {
            out.push(Finding::Overfitting {
                best_step,
                best,
                last,
            });
        }
    }
    if let Some(train) = run.train() {
        let v: Vec<f64> = train
            .points
            .iter()
            .map(|p| p.1)
            .filter(|v| v.is_finite())
            .collect();
        if v.len() >= 6 {
            let q = (v.len() / 4).max(1);
            let (first, last) = (mean(&v[..q]), mean(&v[v.len() - q..]));
            let before = mean(&v[v.len() - 2 * q..v.len() - q]);
            if last > first * 1.1 {
                out.push(Finding::Diverging {
                    from: first,
                    to: last,
                });
            } else if (before - last).abs() <= 0.01 * before.abs().max(1e-9) && last > 1e-3 {
                out.push(Finding::Plateau { value: last });
            } else if last < first {
                out.push(Finding::Learning {
                    from: v[0],
                    to: *v.last().unwrap_or(&last),
                });
            }
        } else if v.len() >= 2 && v.last() < v.first() {
            out.push(Finding::Learning {
                from: v[0],
                to: v[v.len() - 1],
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_state_of_a_hugging_face_trainer() {
        let mut log = Vec::new();
        for step in 1..=20 {
            let loss = 2.0 / step as f64;
            log.push(format!(
                "{{\"step\": {step}, \"epoch\": 0.1, \"loss\": {loss}, \"learning_rate\": 0.0002}}"
            ));
            if step % 4 == 0 {
                // Best at step 8, then up again.
                let eval = 1.0 + ((step as f64) - 8.0).abs() / 10.0;
                log.push(format!("{{\"step\": {step}, \"eval_loss\": {eval}}}"));
            }
        }
        let text = format!(
            "{{\"global_step\": 20, \"log_history\": [{}]}}",
            log.join(",\n")
        );
        let run = parse(&text, Path::new("trainer_state.json")).unwrap();
        assert_eq!(run.axis, "step");
        assert_eq!(run.series[0].name, "eval_loss", "losses first");
        assert_eq!(run.train().unwrap().points.len(), 20);
        assert!(run.get("epoch").is_none(), "an axis, not a curve");
        let found = diagnose(&run);
        assert!(
            found.contains(&Finding::Overfitting {
                best_step: 8.0,
                best: 1.0,
                last: 2.2
            }),
            "{found:?}"
        );
        assert!(
            found.iter().any(|f| matches!(f, Finding::Learning { .. })),
            "{found:?}"
        );
    }

    #[test]
    fn finds_a_broken_or_diverging_run() {
        let csv = "step,train_loss\n1,1.0\n2,1.1\n3,1.3\n4,1.5\n5,2.0\n6,3.0\n7,5.0\n8,nan\n";
        let run = parse(csv, Path::new("metrics.csv")).unwrap();
        let found = diagnose(&run);
        assert!(found.contains(&Finding::NotANumber {
            series: "train_loss".into(),
            step: 8.0
        }));
        assert!(
            found.iter().any(|f| matches!(f, Finding::Diverging { .. })),
            "{found:?}"
        );
        let jsonl = (0..12)
            .map(|i| {
                format!(
                    "{{\"iter\": {i}, \"loss\": {}}}",
                    if i < 4 { 2.0 - i as f64 * 0.3 } else { 0.8 }
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let run = parse(&jsonl, Path::new("log.jsonl")).unwrap();
        assert_eq!(run.axis, "iter");
        let found = diagnose(&run);
        assert!(
            matches!(found[..], [Finding::Plateau { value }] if (value - 0.8).abs() < 1e-9),
            "{found:?}"
        );
        let py = "{\"log_history\": [{\"step\": 1, \"loss\": NaN}]}";
        let run = parse(py, Path::new("trainer_state.json")).unwrap();
        assert!(run.train().unwrap().points[0].1.is_nan());
        assert!(parse("{}", Path::new("x.json")).is_err());
    }

    #[test]
    fn finds_the_state_of_the_last_checkpoint() {
        let dir = std::env::temp_dir().join(format!("vyron-mlruns-{}", std::process::id()));
        for n in [100, 500, 50] {
            let c = dir.join(format!("checkpoint-{n}"));
            std::fs::create_dir_all(&c).unwrap();
            std::fs::write(
                c.join("trainer_state.json"),
                format!("{{\"log_history\": [{{\"step\": {n}, \"loss\": 1.0}}]}}"),
            )
            .unwrap();
        }
        let run = read(&dir).unwrap();
        assert_eq!(run.train().unwrap().points[0].0, 500.0);
        assert!(is_run(Path::new("out/trainer_state.json")));
        assert!(is_run(Path::new("lightning_logs/version_0/metrics.csv")));
        assert!(!is_run(Path::new("data.csv")));
        assert!(is_run(Path::new("train_log.jsonl")));
        assert!(!is_run(Path::new("data/train.jsonl")), "a dataset");
    }

    #[test]
    fn reads_a_log_of_one_line_or_with_the_line_ends_of_windows() {
        let log = Path::new("metrics.jsonl");
        let text = "{\"step\":1,\"loss\":2.0}\r\n{\"step\":2,\"loss\":1.0}\r\n";
        let points =
            |text: &str, path: &Path| parse(text, path).unwrap().train().unwrap().points.clone();
        assert_eq!(points(text, log), [(1.0, 2.0), (2.0, 1.0)]);
        // The same under the name some tools give it, and with spaces.
        assert_eq!(points(text, Path::new("metrics.json")).len(), 2);
        let spaced = text.replace("\r\n", "  \r\n\r\n");
        assert_eq!(points(&spaced, log).len(), 2);
        for end in ["", "\n", "\r\n"] {
            let first = format!("{{\"step\":1,\"loss\":2.0}}{end}");
            assert_eq!(points(&first, log), [(1.0, 2.0)], "{end:?}");
        }
        // The state of a trainer is still one, and still told when it has no
        // history.
        let state = "{\r\n\"global_step\": 4,\r\n\"log_history\": [\r\n{\"step\": 3, \"loss\": 1.5}\r\n]\r\n}\r\n";
        assert_eq!(points(state, Path::new("trainer_state.json")), [(3.0, 1.5)]);
        let none = parse("{\"best_metric\": 1.0}", Path::new("trainer_state.json"));
        assert_eq!(none, Err("no log_history".to_owned()));
    }
}
