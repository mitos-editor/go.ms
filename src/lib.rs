mod output;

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
    fn test_args(&self) -> Vec<String> {
        let timeout = self.timeout.as_deref().unwrap_or("90s");
        vec![
            "go".into(),
            "test".into(),
            "-json".into(),
            "-count=1".into(),
            format!("-timeout={timeout}"),
        ]
    }
}

fn setup(editor: &mut Plugin) {
    editor
        .command(
            "test",
            "Run the current Go package's tests and annotate failures.",
            |ctx, _| run(ctx, false),
        )
        .language("go")
        .code_action("Run Go package tests");
    editor
        .command(
            "test-nearest",
            "Run the Go test under the cursor and annotate failures.",
            |ctx, _| run(ctx, true),
        )
        .language("go")
        .filename("*_test.go")
        .code_action("Run nearest Go test");
}

fn run(ctx: &CommandContext, nearest: bool) -> Result {
    let mut args = ctx.settings::<Settings>()?.test_args();
    let target = if nearest {
        let target = ctx
            .syntax()
            .tag_at_cursor("function", r"^Test([^\p{Ll}]|$)")?
            .ok_or("place the cursor inside a Go test function")?;
        args.push(format!("-run=^{}$", target.name));
        Some(target.name)
    } else {
        None
    };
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
    if exit_code == Some(0) {
        if let Some(name) = target {
            output::check_test(&stdout, &name)?;
        }
        ctx.set_diagnostics(&[])?;
        return ctx.ui().message("Go tests passed");
    }
    let findings = output::findings(&stdout, &stderr, || {
        let package = process
            .run(&["go", "list", "-e", "-f", "{{.Dir}}", "."])
            .ok()?;
        (package.exit_code == Some(0)).then_some(package.stdout)
    });
    let status = if findings.is_empty() {
        let detail = stderr.lines().find(|line| !line.trim().is_empty());
        detail
            .map(|line| {
                format!(
                    "Go tests failed: {}",
                    &line[..line.floor_char_boundary(256)]
                )
            })
            .unwrap_or_else(|| "Go tests failed without a source location".into())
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
