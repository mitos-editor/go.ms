mod measure;
mod output;
mod results;
mod tags;

use mitos_plugin::{
    CommandContext, Diagnostic, FilePosition, JobEvent, Location, Plugin, Result, Severity,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    timeout: Option<String>,
}

impl Settings {
    fn timeout_flag(&self) -> String {
        format!("-timeout={}", self.timeout.as_deref().unwrap_or("90s"))
    }
    fn test_args(&self) -> Vec<String> {
        vec![
            "go".into(),
            "test".into(),
            "-json".into(),
            "-count=1".into(),
            self.timeout_flag(),
        ]
    }
}

fn setup(editor: &mut Plugin) {
    measure::register(editor);
    tags::register(editor);
    let results = editor.decorations("test-results");
    editor
        .command(
            "clear-results",
            "Clear inline test results",
            move |ctx, _| ctx.decorations(results).clear(),
        )
        .language("go")
        .filename("*_test.go");
    editor
        .command(
            "test-results",
            "Browse the latest Go test output",
            |ctx, _| results::show(ctx),
        )
        .language("go");
    for (name, description, tests) in [
        ("test-last", "Repeat the last Go test run", Tests::Last),
        (
            "test-failed",
            "Rerun the tests that failed last time",
            Tests::Failed,
        ),
    ] {
        editor
            .command(name, description, move |ctx, _| run(ctx, tests, results))
            .language("go");
    }
    editor
        .command(
            "test",
            "Run the current Go package's tests and annotate failures.",
            move |ctx, _| run(ctx, Tests::Package, results),
        )
        .language("go")
        .code_action("Run Go package tests");
    editor
        .command(
            "test-nearest",
            "Run the Go test under the cursor and annotate failures.",
            move |ctx, _| {
                let test = ctx
                    .syntax()
                    .tag_at_cursor("function", r"^Test([^\p{Ll}]|$)")?
                    .ok_or("place the cursor inside a Go test function")?;
                run(ctx, Tests::Nearest(&test.name), results)
            },
        )
        .language("go")
        .filename("*_test.go")
        .code_action("Run nearest Go test");
}

#[derive(Clone, Copy)]
enum Tests<'a> {
    Package,
    Nearest(&'a str),
    Last,
    Failed,
}

fn run(ctx: &CommandContext, tests: Tests<'_>, results: mitos_plugin::Layer) -> Result {
    let filter = match tests {
        Tests::Package => Vec::new(),
        Tests::Nearest(name) => vec![name.to_owned()],
        Tests::Last => results::previous(ctx, false)?,
        Tests::Failed => results::previous(ctx, true)?,
    };
    // Each Mitos command owns its diagnostics. Repeat commands would duplicate
    // failures already reported by the original command.
    let publish = matches!(tests, Tests::Package | Tests::Nearest(_));
    let mut args = ctx.settings::<Settings>()?.test_args();
    if !filter.is_empty() {
        args.push(results::pattern(&filter)?);
    }
    args.push(".".into());
    let process = ctx.process();
    process.progress("Running Go tests")?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit_code = process.run_streaming(&args, |event| {
        match event {
            JobEvent::Stdout(bytes) => stdout.extend(bytes),
            JobEvent::Stderr(bytes) => stderr.extend(bytes),
            JobEvent::Exited(_) => {}
        }
        Ok(())
    })?;
    // A chunk may end in the middle of a UTF-8 character or a JSON line.
    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    let snapshot = results::record(ctx, results, &filter, &stdout);
    if exit_code == Some(0) {
        for name in &filter {
            output::check_test(&stdout, name)?;
        }
        if publish {
            ctx.set_diagnostics(&[])?;
        }
        snapshot?;
        return ctx.ui().message("Go tests passed");
    }
    let detail = stderr
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| {
            format!(
                "Go tests failed: {}",
                &line[..line.floor_char_boundary(256)]
            )
        });
    if !publish {
        snapshot?;
        return ctx.ui().message(
            detail
                .as_deref()
                .unwrap_or("Go tests failed. Run :go.test-results to inspect the output"),
        );
    }
    let findings = output::findings(&stdout, &stderr, || {
        let package = process
            .run(&["go", "list", "-e", "-f", "{{.Dir}}", "."])
            .ok()?;
        (package.exit_code == Some(0)).then_some(package.stdout)
    });
    let status = if findings.is_empty() {
        detail.unwrap_or_else(|| "Go tests failed without a source location".into())
    } else if findings.len() == 1 {
        "Go tests failed at 1 source location".into()
    } else {
        format!("Go tests failed at {} source locations", findings.len())
    };
    let diagnostics: Vec<_> = findings
        .into_iter()
        .map(|finding| Diagnostic {
            location: Location::File(FilePosition {
                file: finding.file,
                line: finding.line,
                column: finding.column,
            }),
            severity: Severity::Error,
            message: finding.message,
        })
        .collect();
    ctx.set_diagnostics(&diagnostics)?;
    snapshot?;
    ctx.ui().message(&status)
}

mitos_plugin::export!(setup);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timeout_defaults_to_ninety_seconds() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(
            settings.test_args(),
            ["go", "test", "-json", "-count=1", "-timeout=90s"]
        );
    }

    #[test]
    fn passes_the_configured_duration_to_go() {
        let settings: Settings = serde_json::from_str(r#"{"timeout":"1m15s"}"#).unwrap();
        assert_eq!(settings.test_args().last().unwrap(), "-timeout=1m15s");
        assert!(serde_json::from_str::<Settings>(r#"{"timeout":75}"#).is_err());
    }
}
