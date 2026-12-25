//! The message catalog uses decimal placeholders for a single count.
pub(crate) fn substitute_count(mut template: &str, count: usize) -> Result<String, String> {
    use std::fmt::Write;
    let mut result = String::with_capacity(template.len() + 8);
    let mut auto = None;
    while let Some(i) = template.find(['{', '}']) {
        result.push_str(&template[..i]);
        template = &template[i..];
        if template.starts_with("{{") || template.starts_with("}}") {
            result.push(template.as_bytes()[0] as char);
            template = &template[2..];
            continue;
        }
        let (field, tail) = template.split_once('}').ok_or("missing closing brace")?;
        let automatic = match field {
            "{" | "{:d" => true,
            "{0" | "{0:d" => false,
            _ => return Err("invalid count format".into()),
        };
        if automatic && auto.is_some() || auto == Some(true) {
            return Err("invalid index".into());
        }
        auto = Some(automatic);
        write!(result, "{count}").unwrap();
        template = tail;
    }
    result.push_str(template);
    Ok(result)
}

#[test]
fn actual_messages() {
    for (msg, expected) in [
        ("{:d} items", "42 items"),
        ("You reached {0} points!", "You reached 42 points!"),
        ("Done Loading!\n Loaded {0} songs.", "Done Loading!\n Loaded 42 songs."),
        ("Du hast {0} Punkte erreicht!", "Du hast 42 Punkte erreicht!"),
        ("{{{0}}}", "{42}"),
    ] {
        assert_eq!(substitute_count(msg, 42).unwrap(), expected);
    }
}
