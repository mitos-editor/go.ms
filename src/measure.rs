//! Go's coverage profile uses one-based UTF-8 byte columns.
use crate::Settings;
use mitos_plugin::{CommandContext, Decoration, Layer, PickerAction, PickerItem, Plugin, Result};
use std::collections::BTreeMap;

pub(super) fn register(editor: &mut Plugin) {
    let layer = editor.decorations("coverage");
    editor
        .command(
            "coverage",
            "Show test coverage in the current Go file",
            move |ctx, _| coverage(ctx, layer),
        )
        .language("go")
        .code_action("Show test coverage");
    editor
        .command(
            "clear-coverage",
            "Clear test coverage highlights",
            move |ctx, _| ctx.decorations(layer).clear(),
        )
        .language("go");
    editor
        .command(
            "benchmark",
            "Run Go benchmarks and compare with the previous run",
            |ctx, _| benchmark(ctx),
        )
        .language("go");
}

fn run(ctx: &CommandContext, args: &[&str]) -> Result<String> {
    let out = ctx.process().run(args)?;
    if out.exit_code == Some(0) {
        return Ok(out.stdout);
    }
    let message = [out.stderr, out.stdout].join("\n");
    let detail = message
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("command failed");
    Err(format!(
        "{}: {}",
        args[0],
        detail.chars().take(400).collect::<String>()
    ))
}

fn coverage(ctx: &CommandContext, layer: Layer) -> Result {
    let info = ctx.document().info().ok_or("Open a Go source file")?;
    let name = info.file_name.ok_or("Save the Go source file first")?;
    if info.modified || name.ends_with("_test.go") {
        return Err("Use a saved non-test Go source file for coverage".into());
    }
    let text = ctx.document().contents()?;
    let timeout = ctx.settings::<Settings>()?.timeout_flag();
    ctx.process().progress("Running Go tests with coverage")?;
    // Use a private temporary file, never overwrite a project's cover.out.
    let path = run(ctx, &["mktemp"])?;
    let path = path.trim_end();
    if !path.starts_with('/')
        || !path
            .rsplit('/')
            .next()
            .is_some_and(|s| s.starts_with("tmp."))
    {
        return Err("Coverage requires a Unix mktemp with an absolute temporary path".into());
    }
    let profile = run(
        ctx,
        &[
            "go",
            "test",
            "-count=1",
            &timeout,
            &format!("-coverprofile={path}"),
            ".",
        ],
    )
    .and_then(|_| run(ctx, &["cat", path]));
    let cleanup = run(ctx, &["rm", path]);
    let profile = profile?;
    cleanup?;
    let (items, hit, total) = highlights(&text, &name, &profile)?;
    ctx.decorations(layer).set(&items)?;
    if total == 0 {
        return ctx.ui().message("No coverage data for this file");
    }
    ctx.ui().message(&format!(
        "{name} · {hit}/{total} statements covered ({:.1}%)",
        100.0 * hit as f64 / total as f64
    ))
}

fn highlights(text: &str, name: &str, profile: &str) -> Result<(Vec<Decoration>, u64, u64)> {
    let mut start = 0;
    let lines: Vec<_> = text
        .split_inclusive('\n')
        .map(|s| {
            let line = (start, s);
            start += s.chars().count() as u32;
            line
        })
        .collect();
    let point = |s: &str| -> Option<u32> {
        let (row, col) = s.split_once('.')?;
        let (base, line) = lines.get(row.parse::<usize>().ok()?.checked_sub(1)?)?;
        let prefix = line.get(..col.parse::<usize>().ok()?.checked_sub(1)?)?;
        Some(base + prefix.chars().count() as u32)
    };
    let mut items = Vec::new();
    let (mut hit, mut total) = (0, 0);
    for line in profile.lines().skip(1) {
        let Some((file, data)) = line.rsplit_once(':') else {
            continue;
        };
        if file.rsplit(['/', '\\']).next() != Some(name) {
            continue;
        }
        let mut fields = data.split_whitespace();
        let (a, b) = fields
            .next()
            .and_then(|range| range.split_once(','))
            .ok_or("Invalid Go coverage range")?;
        let statements = fields
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or("Missing statement count")?;
        let count = fields
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or("Missing coverage count")?;
        let lo = point(a).ok_or("Coverage does not match the saved file")?;
        let hi = point(b).ok_or("Coverage does not match the saved file")?;
        if lo >= hi || statements == 0 {
            continue;
        }
        total += u64::from(statements);
        if count > 0 {
            hit += u64::from(statements);
        }
        let scope = if count > 0 { "diff.plus" } else { "diff.minus" };
        items.push(Decoration::highlight(lo..hi, scope));
        if items.len() > 1024 {
            return Err("Too many coverage ranges for one document".into());
        }
    }
    Ok((items, hit, total))
}

type Times = BTreeMap<String, f64>;
fn timings(output: &str) -> Times {
    output
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let name = cols.next()?;
            if !name.starts_with("Benchmark")
                || name.len() > 120
                || cols.next()?.parse::<u64>().is_err()
            {
                return None;
            }
            let value = cols.next()?.parse::<f64>().ok()?;
            (cols.next()? == "ns/op" && value.is_finite() && value > 0.0)
                .then(|| (name.into(), value))
        })
        .take(100)
        .collect()
}

fn comparison(value: f64, baseline: Option<&f64>) -> String {
    match baseline {
        Some(previous) if *previous > 0.0 => {
            format!("{value} ns/op  {:+.1}%", (value / previous - 1.0) * 100.0)
        }
        _ => format!("{value} ns/op  first run"),
    }
}

fn benchmark(ctx: &CommandContext) -> Result {
    let timeout = ctx.settings::<Settings>()?.timeout_flag();
    ctx.process()
        .progress("Running benchmarks for this package")?;
    let output = run(
        ctx,
        &[
            "go",
            "test",
            "-run=^$",
            "-bench=.",
            "-benchmem",
            "-count=1",
            &timeout,
            ".",
        ],
    )?;
    let measurements = timings(&output);
    if measurements.is_empty() {
        return ctx.ui().message("No Go benchmarks with ns/op results");
    }
    let directory = crate::results::directory(ctx)?;
    let storage = ctx.storage().workspace();
    let previous = storage
        .get::<(String, Times)>("benchmark")?
        .filter(|(dir, _)| *dir == directory)
        .map(|(_, t)| t)
        .unwrap_or_default();
    let choices = measurements.iter().map(|(name, &value)| {
        let change = comparison(value, previous.get(name));
        let description = format!("{name} · {change}");
        let mut preview = description.clone();
        if let Some(old) = previous.get(name) {
            preview.push_str(&format!("\nPrevious: {old} ns/op\nLower is faster."));
        }
        (
            PickerItem::new(name, &description).preview(preview),
            PickerAction::Message(description),
        )
    });
    ctx.ui().pick("Go benchmarks", choices)?;
    storage.set("benchmark", &(directory, measurements))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_converts_byte_columns_and_weights_statements() {
        let text = "αabc\nzoo";
        let profile =
            "mode: set\nother.go:1.1,1.3 8 1\npkg/x.go:1.3,1.5 2 1\npkg/x.go:2.1,2.4 1 0\n";
        let (items, hit, total) = highlights(text, "x.go", profile).unwrap();
        assert_eq!((hit, total), (2, 3));
        assert_eq!((items[0].span.start, items[0].span.end), (1, 3));
        assert_eq!((items[1].span.start, items[1].span.end), (5, 8));
        assert!(highlights(text, "x.go", "mode: set\nx.go:1.2,1.3 1 0").is_err());
    }
    #[test]
    fn compares_like_benchmarks() {
        let times = timings("cpu: test\nBenchmarkGet/one-8 8000 24.5 ns/op 0 B/op\nPASS\n");
        assert_eq!(
            comparison(times["BenchmarkGet/one-8"], Some(&20.0)),
            "24.5 ns/op  +22.5%"
        );
    }
}
