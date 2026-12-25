//! What Discord refuses, so the fake refuses it too and a test fails here rather than in someone's Discord (the
//! Python version's `testkit/discord_rules.py`). Each returns what's wrong with a form, in words; nothing means it
//! would be taken. The numbers are Discord's published limits.

use serde_json::Value;

fn len(value: Option<&Value>) -> usize {
    value.and_then(Value::as_str).map_or(0, |s| s.chars().count())
}

fn too_long(what: &str, value: Option<&Value>, most: usize, least: usize) -> Vec<String> {
    let n = len(value);
    if (least..=most).contains(&n) { Vec::new() } else { vec![format!("{what} is {n} characters, and must be {least} to {most}")] }
}

/// A message's embeds.
pub fn embed_problems(embeds: &[Value]) -> Vec<String> {
    let mut found = Vec::new();
    if embeds.len() > 10 {
        found.push(format!("{} embeds, at most 10", embeds.len()));
    }
    let mut total = 0;
    for embed in embeds {
        found.extend(too_long("an embed's title", embed.get("title"), 256, 0));
        found.extend(too_long("an embed's description", embed.get("description"), 4096, 0));
        let footer = embed.get("footer").and_then(|f| f.get("text"));
        let author = embed.get("author").and_then(|a| a.get("name"));
        found.extend(too_long("an embed's footer", footer, 2048, 0));
        found.extend(too_long("an embed's author", author, 256, 0));
        let fields = embed.get("fields").and_then(Value::as_array).cloned().unwrap_or_default();
        if fields.len() > 25 {
            found.push(format!("{} fields in an embed, at most 25", fields.len()));
        }
        for field in &fields {
            found.extend(too_long("a field's name", field.get("name"), 256, 1));
            found.extend(too_long("a field's value", field.get("value"), 1024, 1));
            total += len(field.get("name")) + len(field.get("value"));
        }
        total += len(embed.get("title")) + len(embed.get("description")) + len(footer) + len(author);
    }
    if total > 6000 {
        found.push(format!("{total} characters across the embeds, at most 6000"));
    }
    found
}

fn select_problems(select: &Value) -> Vec<String> {
    let mut found = too_long("a select's custom_id", select.get("custom_id"), 100, 1);
    found.extend(too_long("a select's placeholder", select.get("placeholder"), 150, 0));
    let least = select.get("min_values").and_then(Value::as_u64).unwrap_or(1);
    let most = select.get("max_values").and_then(Value::as_u64).unwrap_or(1);
    if !(least <= most && most <= 25) {
        found.push(format!("a select's min_values {least} and max_values {most} don't make sense"));
    }
    if select.get("type").and_then(Value::as_u64) != Some(3) {
        return found;
    }
    let options = select.get("options").and_then(Value::as_array).cloned().unwrap_or_default();
    if !(1..=25).contains(&options.len()) {
        found.push(format!("a select has {} options, and must have 1 to 25", options.len()));
    }
    for option in &options {
        found.extend(too_long("an option's label", option.get("label"), 100, 1));
        found.extend(too_long("an option's value", option.get("value"), 100, 1));
        found.extend(too_long("an option's description", option.get("description"), 100, 0));
    }
    let mut values: Vec<&str> = options.iter().filter_map(|o| o.get("value").and_then(Value::as_str)).collect();
    let before = values.len();
    values.sort_unstable();
    values.dedup();
    if values.len() != before {
        found.push("two options of a select have the same value".to_owned());
    }
    if options.iter().filter(|o| o.get("default").and_then(Value::as_bool).unwrap_or(false)).count() as u64 > most {
        found.push("more options picked by default than max_values allows".to_owned());
    }
    found
}

/// A message's components.
pub fn component_problems(rows: &[Value]) -> Vec<String> {
    let mut found = Vec::new();
    if rows.len() > 5 {
        found.push(format!("{} rows of components, at most 5", rows.len()));
    }
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        if row.get("type").and_then(Value::as_u64) != Some(1) {
            found.push("a top-level component that isn't a row".to_owned());
            continue;
        }
        let items = row.get("components").and_then(Value::as_array).cloned().unwrap_or_default();
        if !(1..=5).contains(&items.len()) {
            found.push(format!("a row with {} components, and it must have 1 to 5", items.len()));
        }
        let pickers = items.iter().filter(|i| matches!(i.get("type").and_then(Value::as_u64), Some(3 | 5 | 6 | 7 | 8))).count();
        if pickers > 0 && items.len() > 1 {
            found.push("a select must have a row to itself".to_owned());
        }
        for item in &items {
            let custom_id = item.get("custom_id").and_then(Value::as_str).unwrap_or("").to_owned();
            if !custom_id.is_empty() && !seen.insert(custom_id.clone()) {
                found.push(format!("two components with the custom_id {custom_id}"));
            }
            match item.get("type").and_then(Value::as_u64) {
                Some(2) => {
                    found.extend(too_long("a button's label", item.get("label"), 80, 1));
                    let link = item.get("url").is_some();
                    found.extend(too_long("a button's custom_id", item.get("custom_id"), 100, if link { 0 } else { 1 }));
                    if link && item.get("style").and_then(Value::as_u64) != Some(5) {
                        found.push("a link button must be style 5".to_owned());
                    }
                }
                Some(3 | 5 | 6 | 7 | 8) => found.extend(select_problems(item)),
                other => found.push(format!("a component of type {other:?} in a message")),
            }
        }
    }
    found
}

/// What a message (posted, edited or an interaction's answer) holds.
pub fn message_problems(body: &Value, editing: bool, may_be_ephemeral: bool) -> Vec<String> {
    let mut found = too_long("the content", body.get("content"), 2000, 0);
    let embeds = body.get("embeds").and_then(Value::as_array).cloned().unwrap_or_default();
    found.extend(embed_problems(&embeds));
    found.extend(component_problems(&body.get("components").and_then(Value::as_array).cloned().unwrap_or_default()));
    if let Some(allowed) = body.get("allowed_mentions") {
        let parse: Vec<&str> = allowed.get("parse").and_then(Value::as_array).map(|p| p.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        for kind in ["users", "roles"] {
            if parse.contains(&kind) && allowed.get(kind).and_then(Value::as_array).is_some_and(|l| !l.is_empty()) {
                found.push(format!("allowed_mentions parses {kind} and also lists them"));
            }
        }
    }
    let flags = body.get("flags").and_then(Value::as_u64).unwrap_or(0);
    let allowed_flags = 4 | 4096 | if may_be_ephemeral { 64 } else { 0 };
    if flags & !allowed_flags != 0 {
        found.push(format!("flags {flags} can't be set here"));
    }
    let empty = len(body.get("content")) == 0 && embeds.is_empty();
    if !editing && empty {
        found.push("nothing to send: Cannot send an empty message".to_owned());
    }
    found
}

/// A form.
pub fn modal_problems(body: &Value) -> Vec<String> {
    let mut found = too_long("a form's title", body.get("title"), 45, 1);
    found.extend(too_long("a form's custom_id", body.get("custom_id"), 100, 1));
    let parts = body.get("components").and_then(Value::as_array).cloned().unwrap_or_default();
    if !(1..=5).contains(&parts.len()) {
        found.push(format!("a form with {} parts, and it must have 1 to 5", parts.len()));
    }
    for part in &parts {
        let inner = match part.get("type").and_then(Value::as_u64) {
            Some(18) => {
                found.extend(too_long("a form's label", part.get("label"), 45, 1));
                found.extend(too_long("a form's label's description", part.get("description"), 100, 0));
                part.get("component").cloned().unwrap_or(Value::Null)
            }
            Some(1) => {
                let inner = part.get("components").and_then(Value::as_array).and_then(|c| c.first()).cloned().unwrap_or(Value::Null);
                found.extend(too_long("a form's label", inner.get("label"), 45, 1));
                inner
            }
            other => {
                found.push(format!("a form part of type {other:?}"));
                continue;
            }
        };
        match inner.get("type").and_then(Value::as_u64) {
            Some(4) => {
                found.extend(too_long("a text box's placeholder", inner.get("placeholder"), 100, 0));
                found.extend(too_long("a text box's value", inner.get("value"), 4000, 0));
                let most = inner.get("max_length").and_then(Value::as_u64).unwrap_or(4000);
                if most > 4000 {
                    found.push(format!("a text box's max_length is {most}, at most 4000"));
                }
                if len(inner.get("value")) as u64 > most {
                    found.push("a text box starts with more than its max_length".to_owned());
                }
            }
            Some(3 | 5 | 6 | 7 | 8) => found.extend(select_problems(&inner)),
            other => found.push(format!("a form box of type {other:?}")),
        }
    }
    found
}

fn name_ok(name: &str) -> bool {
    (1..=32).contains(&name.chars().count()) && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') && name == name.to_lowercase()
}

fn option_problems(options: &[Value], at: &str) -> Vec<String> {
    let mut found = Vec::new();
    if options.len() > 25 {
        found.push(format!("{at} has {} options, at most 25", options.len()));
    }
    let mut optional = false;
    for option in options {
        let name = option.get("name").and_then(Value::as_str).unwrap_or("");
        if !name_ok(name) {
            found.push(format!("{at}: the option name {name:?} isn't allowed"));
        }
        found.extend(too_long(&format!("{at}: {name}'s description"), option.get("description"), 100, 1));
        if matches!(option.get("type").and_then(Value::as_u64), Some(1 | 2)) {
            found.extend(option_problems(&option.get("options").and_then(Value::as_array).cloned().unwrap_or_default(), &format!("{at} {name}")));
            continue;
        }
        if option.get("required").and_then(Value::as_bool).unwrap_or(false) {
            if optional {
                found.push(format!("{at}: the required option {name} comes after an optional one"));
            }
        } else {
            optional = true;
        }
        if option.get("choices").and_then(Value::as_array).is_some_and(|c| c.len() > 25) {
            found.push(format!("{at}: {name} has more than 25 choices"));
        }
        if option.get("autocomplete").and_then(Value::as_bool).unwrap_or(false) && option.get("choices").is_some() {
            found.push(format!("{at}: {name} has choices and autocomplete both"));
        }
    }
    found
}

/// Commands, as a guild's list.
pub fn command_problems(commands: &[Value]) -> Vec<String> {
    let mut found = Vec::new();
    let slash = commands.iter().filter(|c| c.get("type").and_then(Value::as_u64).unwrap_or(1) == 1).count();
    if slash > 100 {
        found.push(format!("{slash} slash commands, at most 100"));
    }
    let mut names = std::collections::HashSet::new();
    for command in commands {
        let kind = command.get("type").and_then(Value::as_u64).unwrap_or(1);
        let name = command.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
        if !names.insert((kind, name.clone())) {
            found.push(format!("two commands named {name}"));
        }
        if kind == 1 {
            if !name_ok(&name) {
                found.push(format!("the command name {name:?} isn't allowed"));
            }
            found.extend(too_long(&format!("/{name}'s description"), command.get("description"), 100, 1));
            found.extend(option_problems(&command.get("options").and_then(Value::as_array).cloned().unwrap_or_default(), &format!("/{name}")));
        } else {
            found.extend(too_long("a right-click command's name", command.get("name"), 32, 1));
            if command.get("description").is_some_and(|d| d.as_str().is_some_and(|s| !s.is_empty())) {
                found.push(format!("the right-click command {name} has a description"));
            }
        }
    }
    found
}
