mod output;

use mitos_plugin::{CommandContext, Diagnostic, FilePosition, Location, Plugin, Result, Severity};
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
    editor.command(
        "test",
        "Run the current Go package's tests and annotate failures.",
        |ctx, args| run(ctx, args, false),
    );
    editor.command(
        "test-nearest",
        "Run the Go test under the cursor and annotate failures.",
        |ctx, args| run(ctx, args, true),
    );
}

fn run(ctx: &CommandContext, command_args: &[String], nearest: bool) -> Result {
    if !command_args.is_empty() {
        return Err("Go test commands take no arguments".into());
    }
    let mut args = ctx.settings::<Settings>()?.test_args();
    let target = if nearest {
        let buffer = ctx.buffer_info().ok_or("open a Go test file first")?;
        if buffer.language.as_deref() != Some("go")
            || !buffer
                .file_name
                .is_some_and(|name| name.ends_with("_test.go"))
        {
            return Err("open a Go test file to run the nearest test".into());
        }
        let target = ctx
            .tag_at_cursor("function", r"^Test([^\p{Ll}]|$)")?
            .ok_or("place the cursor inside a Go test function")?;
        args.push(format!("-run=^{}$", target.name));
        Some(target.name)
    } else {
        None
    };
    args.push(".".into());
    let result = ctx.run_process(&args)?;
    if result.exit_code == Some(0) {
        if let Some(name) = target {
            output::check_test(&result.stdout, &name)?;
        }
        ctx.set_diagnostics(&[])?;
        return ctx.message("Go tests passed");
    }
    let findings = output::findings(&result.stdout, &result.stderr, || {
        let package = ctx
            .run_process(&["go", "list", "-e", "-f", "{{.Dir}}", "."])
            .ok()?;
        (package.exit_code == Some(0)).then_some(package.stdout)
    });
    let status = if findings.is_empty() {
        let detail = result.stderr.lines().find(|line| !line.trim().is_empty());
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
    ctx.message(&status)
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
