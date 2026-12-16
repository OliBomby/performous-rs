//! Replacement fields used by translated counters and score dates.
use crate::catalog::ffi::chart_locale;

const INVALID: &str = "invalid format specifier";
const MISSING: &str = "argument not found";
const TOO_BIG: &str = "number is too big";

#[derive(Default)]
pub(crate) struct Alignment {
    fill: Option<char>,
    direction: Option<char>,
}

impl Alignment {
    pub(crate) fn parse(spec: &mut &str) -> Self {
        let mut chars = spec.chars();
        let first = chars.next();
        let second = chars.next();
        if let Some(direction @ ('<' | '>' | '^')) = second {
            *spec = chars.as_str();
            Self {
                fill: first,
                direction: Some(direction),
            }
        } else if let Some(direction @ ('<' | '>' | '^')) = first {
            *spec = &spec[1..];
            Self {
                fill: None,
                direction: Some(direction),
            }
        } else {
            Self::default()
        }
    }

    pub(crate) fn pad(
        &self,
        out: &mut String,
        text: &str,
        width: usize,
        default: char,
    ) -> Result<(), &'static str> {
        let extra = width.saturating_sub(text.chars().count());
        let left = match self.direction.unwrap_or(default) {
            '<' => 0,
            '^' => extra / 2,
            _ => extra,
        };
        let fill = self.fill.unwrap_or(' ');
        out.try_reserve(
            extra
                .saturating_mul(fill.len_utf8())
                .saturating_add(text.len()),
        )
        .map_err(|_| TOO_BIG)?;
        out.extend(std::iter::repeat_n(fill, left));
        out.push_str(text);
        out.extend(std::iter::repeat_n(fill, extra - left));
        Ok(())
    }
}

pub(crate) fn field_width(spec: &mut &str) -> Result<usize, &'static str> {
    let end = spec.bytes().take_while(u8::is_ascii_digit).count();
    if end == 0 {
        return Ok(0);
    }
    let width = spec[..end].parse::<i32>().map_err(|_| TOO_BIG)?;
    *spec = &spec[end..];
    Ok(width as usize)
}

// There is only one unsigned argument. A translation may repeat it by
// explicit index or use it as its own dynamic width.
fn count_field(out: &mut String, mut spec: &str, count: usize) -> Result<(), String> {
    use std::fmt::Write;
    if matches!(spec, "" | "d") {
        write!(out, "{count}").unwrap();
        return Ok(());
    }
    let mut alignment = Alignment::parse(&mut spec);
    let alternate = spec.starts_with('#');
    if alternate {
        spec = &spec[1..];
    }
    let zero = spec.starts_with('0');
    if zero {
        spec = &spec[1..];
    }
    let width = if let Some(tail) = spec.strip_prefix("{0}") {
        spec = tail;
        i32::try_from(count).map_err(|_| TOO_BIG)? as usize
    } else {
        field_width(&mut spec)?
    };
    let localized = spec.starts_with('L');
    if localized {
        spec = &spec[1..];
    }
    // The locale facet formats unsigned values in decimal even with an
    // explicit base or character presentation.
    if localized && matches!(spec, "x" | "X" | "o" | "b" | "B" | "c") {
        spec = "d";
    }
    let (prefix, mut digits) = match spec {
        "" | "d" => ("", count.to_string()),
        "x" => ("0x", format!("{count:x}")),
        "X" => ("0X", format!("{count:X}")),
        "o" => (if count == 0 { "" } else { "0" }, format!("{count:o}")),
        "b" => ("0b", format!("{count:b}")),
        "B" => ("0B", format!("{count:b}")),
        "c" => (
            "",
            String::from_utf8(vec![count as u8]).map_err(|e| e.to_string())?,
        ),
        _ => return Err(INVALID.into()),
    };
    if localized {
        let grouping = chart_locale()
            .and_then(|host| host.locale().grouping())
            .map_err(|e| e.to_string())?;
        grouping.group_digits(&mut digits);
    }
    let prefix = if alternate { prefix } else { "" };
    if zero && alignment.direction.is_none() {
        out.push_str(prefix);
        alignment.fill = Some('0');
        alignment.pad(out, &digits, width.saturating_sub(prefix.len()), '>')?;
    } else {
        digits.insert_str(0, prefix);
        alignment.pad(out, &digits, width, if spec == "c" { '<' } else { '>' })?;
    }
    Ok(())
}

pub(crate) fn substitute_count(mut template: &str, count: usize) -> Result<String, String> {
    let mut result = String::with_capacity(template.len());
    let mut automatic = None;
    while let Some(index) = template.find(['{', '}']) {
        result.push_str(&template[..index]);
        template = &template[index..];
        if let Some(tail) = template.strip_prefix("{{") {
            result.push('{');
            template = tail;
        } else if let Some(tail) = template.strip_prefix("}}") {
            result.push('}');
            template = tail;
        } else {
            let body = template
                .strip_prefix('{')
                .ok_or("unmatched '}' in format string")?;
            let end = body.find([':', '}']).ok_or("invalid format string")?;
            let auto = match &body[..end] {
                "" => true,
                "0" => false,
                name if name.starts_with('0') => return Err("invalid format string".into()),
                _ => return Err(MISSING.into()),
            };
            match (automatic, auto) {
                (Some(true), true) => return Err(MISSING.into()),
                (Some(true), false) => {
                    return Err("cannot switch from automatic to manual argument indexing".into());
                }
                (Some(false), true) => {
                    return Err("cannot switch from manual to automatic argument indexing".into());
                }
                _ => automatic = Some(auto),
            }
            let spec = body[end..].strip_prefix(':').unwrap_or(&body[end..]);
            let (mut field, mut tail) =
                spec.split_once('}').ok_or("missing '}' in format string")?;
            if let Some((_, width)) = field.split_once('{') {
                if width != "0" {
                    return Err(MISSING.into());
                }
                if auto {
                    return Err("cannot switch from automatic to manual argument indexing".into());
                }
                tail = tail
                    .split_once('}')
                    .ok_or("missing '}' in format string")?
                    .1;
                field = &spec[..spec.len() - tail.len() - 1];
            }
            count_field(&mut result, field, count)?;
            template = tail;
        }
    }
    result.push_str(template);
    Ok(result)
}
