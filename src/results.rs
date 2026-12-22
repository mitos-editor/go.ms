//! Summarize go test's event stream once for reruns, inline results and the picker.
use crate::output::{events, location};
use mitos_plugin::{
    CommandContext, Decoration, Layer, PickerAction, PickerItem, PickerTone, Result,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize)]
struct LastRun {
    directory: String,
    filter: Vec<String>,
    failed: Vec<String>,
}

pub(super) fn directory(ctx: &CommandContext) -> Result<String> {
    ctx.document()
        .info()
        .and_then(|i| i.path)
        .and_then(|s| s.rsplit_once(['/', '\\']).map(|(dir, _)| dir.to_owned()))
        .ok_or("Save a Go file in the package first".into())
}

pub(super) fn previous(ctx: &CommandContext, failed: bool) -> Result<Vec<String>> {
    let last: LastRun = ctx
        .storage()
        .workspace()
        .get("last-test")?
        .ok_or("Run Go tests in this workspace first")?;
    if directory(ctx)? != last.directory {
        return Err(format!(
            "Open a file in {} to repeat the last run",
            last.directory
        ));
    }
    if failed && last.failed.is_empty() {
        return Err("The last run had no failing tests".into());
    }
    Ok(if failed { last.failed } else { last.filter })
}

pub(super) fn pattern(names: &[String]) -> Result<String> {
    if names
        .iter()
        .any(|name| name.is_empty() || !name.chars().all(|c| c == '_' || c.is_alphanumeric()))
    {
        return Err("Invalid test name".into());
    }
    Ok(format!("-run=^({})$", names.join("|")))
}

#[derive(Default, Serialize, Deserialize)]
struct Report {
    name: String,
    outcome: String,
    elapsed: Option<f64>,
    output: String,
    target: Option<(String, u32)>,
}

impl Report {
    fn timing(&self) -> String {
        match self.elapsed {
            Some(t) if t > 0.0 => format!("  {:.0} ms", t * 1000.0),
            _ => String::new(),
        }
    }

    fn choice(self) -> (PickerItem, PickerAction) {
        let tone = match self.outcome.as_str() {
            "fail" => PickerTone::Error,
            "pass" => PickerTone::Success,
            _ => PickerTone::Warning,
        };
        let label = format!("{}{}", self.outcome.to_uppercase(), self.timing());
        let mut row = PickerItem::new(&self.name, &self.name)
            .detail(&label, tone)
            .preview(format!("{} · {label}\n\n{}", self.name, self.output));
        let action = if let Some((path, line)) = self.target {
            row = row.location(&path, Some(line));
            PickerAction::open_file(path, Some(line))
        } else {
            PickerAction::Message(format!("{} · {label}", self.name))
        };
        (row, action)
    }
}

fn reports(stdout: &str) -> Vec<Report> {
    let mut by_name = BTreeMap::new();
    for event in events(stdout) {
        let Some(test) = event.test else {
            continue;
        };
        let row = by_name.entry(test.clone()).or_insert_with(|| Report {
            name: test,
            ..Report::default()
        });
        match event.action.as_str() {
            "output" => {
                let Some(line) = event.output else { continue };
                if row.target.is_none()
                    && let Some((file, line, _, _)) = location(&line)
                    && !file.contains(['/', '\\'])
                    && !file.contains(char::is_control)
                {
                    row.target = Some((file, line));
                }
                if row.output.len() < 2048 {
                    let rest = 2048 - row.output.len();
                    row.output.extend(
                        line[..line.floor_char_boundary(rest.min(line.len()))]
                            .chars()
                            .filter(|ch| !ch.is_control() || matches!(ch, '\t' | '\n')),
                    );
                }
            }
            "pass" | "fail" | "skip" => {
                row.outcome = event.action;
                row.elapsed = event.elapsed;
            }
            _ => {}
        }
    }
    let mut reports: Vec<_> = by_name
        .into_values()
        .filter(|r| !r.outcome.is_empty())
        .collect();
    reports.sort_by_key(|r| match r.outcome.as_str() {
        "fail" => 0,
        "skip" => 1,
        _ => 2,
    });
    reports
}

fn failed(rows: &[Report]) -> Vec<String> {
    rows.iter()
        .filter(|r| r.outcome == "fail")
        .map(|r| r.name.split('/').next().unwrap().to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

// The session store encodes each value as a JSON string. Include escaped
// characters in the budget and leave room for the workspace and row separators.
fn limit_snapshot(rows: &mut Vec<Report>) {
    let mut remaining = 48 * 1024;
    rows.truncate(256);
    rows.retain(|row| {
        if row.name.is_empty() || row.name.len() > 1000 || row.name.contains(char::is_control) {
            return false;
        }
        let Ok(bytes) = serde_json::to_string(row).and_then(|s| serde_json::to_vec(&s)) else {
            return false;
        };
        if bytes.len() > remaining {
            return false;
        }
        remaining -= bytes.len();
        true
    });
}

// Test output is kept in memory only. Persist just enough to repeat the run.
pub(super) fn record(
    ctx: &CommandContext,
    layer: Layer,
    filter: &[String],
    stdout: &str,
) -> Result {
    let mut rows = reports(stdout);
    let directory = directory(ctx)?;
    let workspace = ctx.workspace_root()?;
    let package = directory
        .strip_prefix(&workspace)
        .filter(|s| s.is_empty() || s.starts_with(['/', '\\']))
        .map(|s| s.trim_start_matches(['/', '\\']).replace('\\', "/"));
    for row in &mut rows {
        if let Some((file, _)) = &mut row.target {
            match &package {
                Some(dir) if !dir.is_empty() => *file = format!("{dir}/{file}"),
                Some(_) => (),
                None => row.target = None,
            }
        }
    }
    if let Some(file) = ctx.document().info()
        && !file.modified
        && let Some(name) = file.file_name.filter(|s| s.ends_with("_test.go"))
        && let Ok(text) = ctx.document().contents()
    {
        let path = package.map(|dir| {
            if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            }
        });
        let marks = markers(&text, &mut rows, path.as_deref());
        ctx.decorations(layer).set(&marks)?;
    }

    let last = LastRun {
        directory,
        filter: filter.to_vec(),
        failed: failed(&rows),
    };
    ctx.storage().workspace().set("last-test", &last)?;
    let total = rows.len();
    limit_snapshot(&mut rows);
    ctx.storage()
        .session()
        .set("test-results", &(workspace, total, rows))
}

pub(super) fn show(ctx: &CommandContext) -> Result {
    let Some((workspace, total, rows)) = ctx
        .storage()
        .session()
        .get::<(String, usize, Vec<Report>)>("test-results")?
    else {
        return ctx.ui().message("Run tests to see results");
    };
    if workspace != ctx.workspace_root()? || rows.is_empty() {
        return ctx.ui().message("No test results for this workspace");
    }
    ctx.ui().pick(
        &format!("Go tests · {} of {total}", rows.len()),
        rows.into_iter().map(Report::choice),
    )
}

fn markers(text: &str, rows: &mut [Report], path: Option<&str>) -> Vec<Decoration> {
    let mut results: BTreeMap<_, _> = rows
        .iter_mut()
        .filter(|r| !r.name.contains('/'))
        .map(|r| (r.name.clone(), r))
        .collect();
    let mut offset = 0;
    let mut items = Vec::new();
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.chars().count() as u32;
        let declaration = line.trim_end_matches(['\r', '\n']);
        let Some(name) = declaration
            .trim_start()
            .strip_prefix("func ")
            .and_then(|s| s.split_once('('))
            .map(|(name, _)| name.trim())
        else {
            continue;
        };
        let Some(row) = results.remove(name) else {
            continue;
        };
        if row.target.is_none() {
            row.target = path.map(|path| (path.to_string(), i as u32 + 1));
        }
        let (mark, scope) = match row.outcome.as_str() {
            "pass" => ('+', "diagnostic.info"),
            "fail" => ('!', "diagnostic.error"),
            _ => ('-', "diagnostic.warning"),
        };
        let text = format!("    {}{}", row.outcome.to_uppercase(), row.timing());
        items.push(Decoration::gutter(start, mark, scope));
        items.push(Decoration::virtual_text(
            start + declaration.chars().count() as u32,
            &text,
            scope,
        ));
        if items.len() >= 1024 {
            break;
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_subtests_repeat_the_parent_once() {
        let input = r#"{"Action":"fail","Test":"TestA/broken"}
{"Action":"fail","Test":"TestA"}
{"Action":"pass","Test":"TestB"}
{"Action":"fail","Test":"TestC"}
{"Action":"fail"}"#;
        assert_eq!(
            pattern(&failed(&reports(input))).unwrap(),
            "-run=^(TestA|TestC)$"
        );
        assert!(pattern(&["Test.*".into()]).is_err());
    }
    #[test]
    fn keeps_failure_locations_and_output() {
        let input = r#"{"Action":"output","Test":"TestA","Output":"    foo_test.go:12: oops\n"}
{"Action":"fail","Test":"TestA"}"#;
        let rows = reports(input);
        assert!(rows[0].output.contains("oops"));
        assert_eq!(rows[0].target, Some(("foo_test.go".into(), 12)));
    }

    #[test]
    fn keeps_even_escape_heavy_output_within_the_session_limit() {
        let mut rows: Vec<_> = (0..100)
            .map(|i| Report {
                name: format!("Test{i}"),
                output: "\\".repeat(2048),
                ..Report::default()
            })
            .collect();
        limit_snapshot(&mut rows);
        assert!(!rows.is_empty());
        let stored = serde_json::to_string(&rows).unwrap();
        assert!(serde_json::to_vec(&stored).unwrap().len() < 64 * 1024);
    }

    #[test]
    fn places_one_result_per_parent_at_character_offsets() {
        let text = "// π\r\nfunc TestA(t *testing.T) {\r\n}\r\nfunc TestB() {}\r\nfunc TestC() {}";
        let stream = r#"{"Action":"pass","Test":"TestA/child","Elapsed":1.0}
{"Action":"fail","Test":"TestA","Elapsed":0.042}
{"Action":"skip","Test":"TestB"}
{"Action":"pass","Test":"TestC","Elapsed":0}
{"Action":"fail"}"#;
        let result = markers(text, &mut reports(stream), None);
        assert_eq!(result.len(), 6);
        assert_eq!(result[0].span.start, 6);
        assert_eq!(
            result[1].span.start,
            6 + "func TestA(t *testing.T) {".len() as u32
        );
        assert_eq!(result[1].text.trim(), "FAIL  42 ms");
        assert_eq!(result[3].text.trim(), "SKIP");
        assert_eq!(result[5].text.trim(), "PASS");
    }
}
