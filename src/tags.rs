//! Edit tags in the enclosing struct without formatting or rewriting the rest of the file.
use mitos_plugin::{CommandContext, Plugin, Result, TextEdit};

pub(super) fn register(editor: &mut Plugin) {
    for (name, description, add) in [
        ("add-tags", "Add missing JSON tags to this struct", true),
        ("remove-tags", "Remove JSON tags from this struct", false),
    ] {
        editor
            .command(name, description, move |ctx, _| edit(ctx, add))
            .language("go")
            .code_action(description);
    }
}

fn edit(ctx: &CommandContext, add: bool) -> Result {
    let doc = ctx.document();
    let mut path = ctx.syntax().path(ctx.selection().cursor()?)?;
    // The cursor may be on the type name immediately before the struct.
    if !path.iter().any(|n| n.kind == "struct_type")
        && let Some(spec) = path
            .iter()
            .find(|n| n.kind == "type_spec" || n.kind == "type_declaration")
    {
        let start = spec.range.start;
        let text = doc.text(spec.range)?;
        if let Some((before, _)) = text.split_once("struct") {
            path = ctx.syntax().path(start + before.chars().count() as u32)?;
        }
    }
    let item = path
        .iter()
        .find(|n| n.kind == "struct_type")
        .ok_or("Place the cursor inside a Go struct")?;
    let start = doc.position(item.range.start)?.line;
    let end = doc.position(item.range.end)?.line;
    let mut edits = Vec::new();
    for line in start..=end {
        let content = doc.line(line)?;
        let trimmed = content.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('/') {
            continue;
        }
        let column = content[..content.len() - trimmed.len()].chars().count() as u32;
        let offset = doc.offset(mitos_plugin::Position { line, column })?;
        let nodes = ctx.syntax().path(offset)?;
        let mut iter = nodes.iter();
        let Some(id) = iter.next().filter(|n| n.kind == "field_identifier") else {
            continue;
        };
        let Some(field) = iter.next().filter(|n| n.kind == "field_declaration") else {
            continue;
        };
        if !iter
            .find(|n| n.kind == "struct_type")
            .is_some_and(|s| s.range.start == item.range.start)
        {
            continue;
        }
        let name = doc.text(id.range)?;
        if !name.starts_with(char::is_uppercase) {
            continue;
        }
        let tail = doc.text(id.range.end..field.range.end)?;
        if let Some(new) = update(&name, &tail, add) {
            edits.push(TextEdit::new(id.range.end..field.range.end, new));
        }
    }
    if edits.is_empty() {
        return ctx.ui().message("No JSON tags to change");
    }
    doc.edit(&edits)
}

fn snake_case(name: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars().peekable();
    let mut previous = None;
    while let Some(c) = chars.next() {
        if c.is_uppercase()
            && previous.is_some_and(|p: char| {
                p != '_' && (!p.is_uppercase() || chars.peek().is_some_and(|x| x.is_lowercase()))
            })
        {
            out.push('_');
        }
        out.extend(c.to_lowercase());
        previous = Some(c);
    }
    out
}

// Only rewrite well-formed raw tags. Quoted values can contain spaces and escapes.
fn tags(mut s: &str) -> Option<Vec<(&str, &str)>> {
    let mut result = Vec::new();
    while !s.trim_start().is_empty() {
        s = s.trim_start();
        let (key, value) = s.split_once(":\"")?;
        if key.is_empty() || key.contains(char::is_whitespace) {
            return None;
        }
        let mut chars = value.char_indices();
        let end = loop {
            match chars.next()? {
                (_, '\\') => {
                    chars.next()?;
                }
                (i, '"') => break key.len() + 2 + i + 1,
                _ => {}
            }
        };
        let (tag, rest) = s.split_at(end);
        if !rest.is_empty() && !rest.starts_with(' ') {
            return None;
        }
        result.push((key, tag));
        s = rest;
    }
    Some(result)
}

fn update(name: &str, tail: &str, add: bool) -> Option<String> {
    if tail.trim_start().starts_with(',') || tail.ends_with('"') || tail.contains('\n') {
        return None;
    }
    let (ty, raw) = match tail.strip_suffix('`') {
        Some(s) => s.rsplit_once('`')?,
        None => (tail, ""),
    };
    let ty = ty.trim_end();
    let mut parts = tags(raw)?;
    let has_json = parts.iter().any(|(key, _)| *key == "json");
    if has_json == add {
        return None;
    }
    let json = format!("json:\"{}\"", snake_case(name));
    if add {
        parts.push(("json", &json));
    } else {
        parts.retain(|(key, _)| *key != "json");
    }
    if parts.is_empty() {
        return Some(ty.into());
    }
    let tags = parts
        .into_iter()
        .map(|(_, tag)| tag)
        .collect::<Vec<_>>()
        .join(" ");
    Some(format!("{ty} `{tags}`"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_other_tags_and_respects_existing_json() {
        assert_eq!(
            update("UserID", " int", true).unwrap(),
            " int `json:\"user_id\"`"
        );
        assert_eq!(
            update("URLPath", " string `db:\"x y\"`", true).unwrap(),
            " string `db:\"x y\" json:\"url_path\"`"
        );
        assert!(update("ID", " int `json:\"-\"`", true).is_none());
        assert_eq!(
            update("ID", " int `json:\"id,omitempty\" db:\"id\"`", false).unwrap(),
            " int `db:\"id\"`"
        );
        assert_eq!(update("ID", " int `json:\"id\"`", false).unwrap(), " int");
        assert!(update("A", ", B int", true).is_none());
        assert!(update("A", " string `bad`", true).is_none());
    }
}
