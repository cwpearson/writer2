use std::collections::HashSet;

use serde_json::{Value, json};

#[derive(Debug, Clone, Copy)]
pub struct QuoteSpan {
    pub start: usize,
    pub end: usize,
}

pub fn valid_delta(raw: &str) -> bool {
    match serde_json::from_str::<Value>(raw) {
        Ok(value) => value.get("ops").and_then(Value::as_array).is_some(),
        Err(_) => false,
    }
}

pub fn plain_delta(raw: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    let Some(ops) = value.get("ops").and_then(Value::as_array) else {
        return false;
    };
    ops.iter().all(|op| {
        let Some(map) = op.as_object() else {
            return false;
        };
        map.len() == 1 && map.get("insert").map(Value::is_string).unwrap_or(false)
    })
}

pub fn delta_raw_text(raw: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return String::new();
    };
    let mut out = String::new();
    if let Some(ops) = value.get("ops").and_then(Value::as_array) {
        for op in ops {
            if let Some(text) = op.get("insert").and_then(Value::as_str) {
                out.push_str(text);
            }
        }
    }
    out
}

pub fn delta_text(raw: &str) -> String {
    delta_raw_text(raw).trim().to_string()
}

fn collect_local_media_ids(value: &Value, ids: &mut HashSet<i64>) {
    match value {
        Value::String(text) => {
            if let Some(rest) = text.strip_prefix("writer-media://localhost/") {
                let id = rest
                    .split(['/', '?', '#'])
                    .next()
                    .and_then(|part| part.parse::<i64>().ok());
                if let Some(id) = id
                    && id > 0
                {
                    ids.insert(id);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_local_media_ids(item, ids);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_local_media_ids(item, ids);
            }
        }
        _ => {}
    }
}

/// Collects local media ids referenced by a delta. Returns `None` when the
/// delta itself is malformed so garbage collection can abort instead of
/// treating a broken scene as having no images.
pub fn local_media_ids(raw: &str) -> Option<HashSet<i64>> {
    let value: Value = serde_json::from_str(raw).ok()?;
    value.get("ops").and_then(Value::as_array)?;
    let mut ids = HashSet::new();
    collect_local_media_ids(&value, &mut ids);
    Some(ids)
}

pub fn word_count(text: &str) -> i64 {
    text.split_whitespace().count() as i64
}

pub fn first_n(text: &str, n: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() > n {
        format!("{}…", chars[..n].iter().collect::<String>())
    } else {
        text.to_string()
    }
}

pub fn scene_label(scene: &crate::models::Scene) -> String {
    let summary = scene.summary.trim();
    if summary.is_empty() {
        "Untitled scene".to_string()
    } else {
        summary.to_string()
    }
}

pub fn find_char_spans(hay: &[char], needle: &[char]) -> Vec<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..=hay.len() - needle.len() {
        if hay[i..i + needle.len()] == *needle {
            out.push(i);
        }
    }
    out
}

pub fn locate_quote_spans(text: &str, quote: &str) -> Vec<QuoteSpan> {
    if quote.is_empty() {
        return Vec::new();
    }
    let hay: Vec<char> = text.chars().collect();
    let needle: Vec<char> = quote.chars().collect();
    let exact = find_char_spans(&hay, &needle);
    if !exact.is_empty() {
        return exact
            .into_iter()
            .map(|start| QuoteSpan {
                start,
                end: start + needle.len(),
            })
            .collect();
    }
    let trimmed = quote.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let (norm_hay, mapping) = normalize_whitespace_chars(text);
    let (norm_needle, _) = normalize_whitespace_chars(trimmed);
    let mut out = Vec::new();
    for start in find_char_spans(&norm_hay, &norm_needle) {
        let end_idx = start + norm_needle.len() - 1;
        if end_idx >= mapping.len() {
            continue;
        }
        out.push(QuoteSpan {
            start: mapping[start],
            end: mapping[end_idx] + 1,
        });
    }
    out
}

pub fn locate_quote(text: &str, quote: &str, occurrence: Option<i64>) -> Option<QuoteSpan> {
    let spans = locate_quote_spans(text, quote);
    let index = occurrence.unwrap_or(0);
    if index < 0 || index as usize >= spans.len() {
        return None;
    }
    Some(spans[index as usize])
}

fn normalize_whitespace_chars(text: &str) -> (Vec<char>, Vec<usize>) {
    let mut out = Vec::new();
    let mut mapping = Vec::new();
    let mut in_whitespace = false;
    for (i, ch) in text.chars().enumerate() {
        if ch.is_whitespace() {
            if !in_whitespace {
                out.push(' ');
                mapping.push(i);
                in_whitespace = true;
            }
            continue;
        }
        out.push(ch);
        mapping.push(i);
        in_whitespace = false;
    }
    (out, mapping)
}

fn op_insert_text(op: &Value) -> Option<String> {
    op.get("insert").and_then(Value::as_str).map(str::to_string)
}

fn attrs_at_rune(ops: &[Value], index: usize) -> Option<Value> {
    let mut seen = 0usize;
    for op in ops {
        if let Some(text) = op_insert_text(op) {
            let length = text.chars().count();
            if index < seen + length {
                return op.get("attributes").cloned();
            }
            seen += length;
        }
    }
    None
}

fn append_text_op(out: &mut Vec<Value>, text: &str, attrs: Option<Value>) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && let Some(existing) = last.get("insert").and_then(Value::as_str)
    {
        let last_attrs = last.get("attributes");
        let attrs_match = match (last_attrs, attrs.as_ref()) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        if attrs_match {
            let merged = format!("{existing}{text}");
            last["insert"] = Value::String(merged);
            return;
        }
    }
    let mut op = serde_json::Map::new();
    op.insert("insert".into(), Value::String(text.to_string()));
    if let Some(attrs) = attrs {
        op.insert("attributes".into(), attrs);
    }
    out.push(Value::Object(op));
}

/// Replace a rune range in a Quill delta. Formatting on unchanged spans is
/// preserved; the replacement inherits the attributes of the first replaced rune.
pub fn replace_delta_range(
    raw: &str,
    start: usize,
    end: usize,
    replacement: &str,
) -> Result<(String, bool), String> {
    let doc: Value = serde_json::from_str(raw)
        .map_err(|err| format!("scene content is not a readable delta: {err}"))?;
    let ops = doc
        .get("ops")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| "scene content is not a readable delta".to_string())?;
    if start >= end {
        return Err("invalid replacement range".into());
    }
    let total: usize = ops
        .iter()
        .filter_map(op_insert_text)
        .map(|text| text.chars().count())
        .sum();
    if end > total {
        return Err("replacement range is outside the scene text".into());
    }

    let replacement_attrs = attrs_at_rune(&ops, start);
    let mut out: Vec<Value> = Vec::with_capacity(ops.len() + 2);
    let mut rune_index = 0usize;
    let mut inserted = false;

    for op in &ops {
        let Some(text) = op_insert_text(op) else {
            if start <= rune_index && rune_index < end {
                return Err("the query spans an embedded object and cannot be replaced".into());
            }
            if !inserted && rune_index >= start {
                append_text_op(&mut out, replacement, replacement_attrs.clone());
                inserted = true;
            }
            out.push(op.clone());
            continue;
        };
        let runes: Vec<char> = text.chars().collect();
        let mut pos = 0usize;
        while pos < runes.len() {
            let global = rune_index + pos;
            if !inserted && global == start {
                append_text_op(&mut out, replacement, replacement_attrs.clone());
                inserted = true;
            }
            if global >= start && global < end {
                pos += 1;
                continue;
            }
            let mut next = pos;
            while next < runes.len() {
                let g = rune_index + next;
                if (!inserted && g == start) || (g >= start && g < end) {
                    break;
                }
                next += 1;
            }
            let chunk: String = runes[pos..next].iter().collect();
            append_text_op(&mut out, &chunk, op.get("attributes").cloned());
            pos = next;
        }
        rune_index += runes.len();
    }
    if !inserted {
        append_text_op(&mut out, replacement, replacement_attrs);
    }

    let next = json!({ "ops": out });
    let encoded = serde_json::to_string(&next).map_err(|err| err.to_string())?;
    if encoded == raw {
        Ok((raw.to_string(), false))
    } else {
        Ok((encoded, true))
    }
}

pub fn match_rune_offsets(text: &[char], query: &str) -> Vec<usize> {
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() || needle.len() > text.len() {
        return Vec::new();
    }
    let mut offsets = Vec::new();
    let mut i = 0usize;
    while i + needle.len() <= text.len() {
        if text[i..i + needle.len()] == *needle {
            offsets.push(i);
            i += needle.len();
        } else {
            i += 1;
        }
    }
    offsets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_helpers() {
        let raw = r#"{"ops":[{"insert":"Hello "},{"insert":"world\n"}]}"#;
        assert!(valid_delta(raw));
        assert!(plain_delta(raw));
        assert_eq!(delta_raw_text(raw), "Hello world\n");
        assert_eq!(delta_text(raw), "Hello world");
        assert_eq!(word_count("one two three"), 3);
        assert!(!plain_delta(
            r#"{"ops":[{"insert":"x","attributes":{"bold":true}}]}"#
        ));
    }

    #[test]
    fn replace_preserves_formatting() {
        let raw =
            r#"{"ops":[{"insert":"Hello "},{"insert":"world\n","attributes":{"bold":true}}]}"#;
        let (out, changed) = replace_delta_range(raw, 6, 11, "there").unwrap();
        assert!(changed);
        assert_eq!(delta_raw_text(&out), "Hello there\n");
    }

    #[test]
    fn quote_lookup_uses_occurrence() {
        let text = "a cat and a cat";
        let first = locate_quote(text, "cat", None).unwrap();
        assert_eq!(first.start, 2);
        let second = locate_quote(text, "cat", Some(1)).unwrap();
        assert_eq!(second.start, 12);
    }

    #[test]
    fn replace_refuses_embedded_objects() {
        let raw = r#"{"ops":[{"insert":"a"},{"insert":{"image":"x"}},{"insert":"b"}]}"#;
        let err = replace_delta_range(raw, 1, 2, "z").unwrap_err();
        assert!(err.contains("embedded object"));
    }

    #[test]
    fn extracts_local_media_ids() {
        let raw = r#"{"ops":[
            {"insert":"see "},
            {"insert":{"image":"writer-media://localhost/12"}},
            {"insert":" and "},
            {"insert":{"image":"writer-media://localhost/7/extra?x=1"}},
            {"insert":{"image":"https://example.com/3.png"}}
        ]}"#;
        let ids = local_media_ids(raw).unwrap();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&12));
        assert!(ids.contains(&7));
        assert!(local_media_ids(r#"{"ops":[]}"#).unwrap().is_empty());
        assert!(local_media_ids("not json").is_none());
        assert!(local_media_ids(r#"{"no_ops":[]}"#).is_none());
    }

    #[test]
    fn quote_lookup_falls_back_to_whitespace() {
        let spans = locate_quote_spans("one   two\nthree", "two three");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].start, 6);
    }
}
