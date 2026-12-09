//! Owns the translation boundary inside a single Markdown document. Offsets refer
//! to the original UTF-8 bytes and are never persisted. The caller owns file I/O,
//! transactions, and whole-document locale fallback. A partial patch requires an
//! existing translation with matching protected markup. Each edit is checked
//! against its source text and replaying it preserves the same localized bytes.

use anyhow::{Context, Result, ensure};
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, ops::Range};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub id: String,
    pub source_hash: String,
    pub text: String,
}

struct Slot {
    id: String,
    range: Range<usize>,
    text: String,
    yaml: bool,
}

fn source_hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

const METADATA_FIELDS: [&str; 2] = ["title", "description"];

// A single-line scalar may contain a quoted '#'. A comment boundary is only
// accepted when the complete prefix decodes to the actual value of this field.
fn scalar_range(line: &str, value: &str) -> Option<Range<usize>> {
    let start = line.len() - line.trim_start().len();
    let ends = line
        .match_indices('#')
        .filter_map(|(i, _)| line[..i].ends_with(char::is_whitespace).then_some(i));
    for end in ends.chain(std::iter::once(line.len())) {
        let raw = line[..end].trim();
        if raw.is_empty() || raw.starts_with(['&', '*', '!', '>', '|']) {
            continue;
        }
        if serde_yaml::from_str::<serde_yaml::Value>(raw)
            .is_ok_and(|parsed| parsed.as_str() == Some(value))
        {
            return Some(start..start + raw.len());
        }
    }
    None
}

fn metadata_slot(line: &str, offset: usize, metadata: &serde_yaml::Value) -> Option<Slot> {
    let (field, tail) = line.split_once(':')?;
    if !METADATA_FIELDS.contains(&field) {
        return None;
    }
    let text = metadata.get(field)?.as_str()?;
    let range = scalar_range(tail.trim_end_matches(['\r', '\n']), text)?;
    let base = offset + field.len() + 1;
    Some(Slot {
        id: format!("frontmatter.{field}"),
        range: base + range.start..base + range.end,
        text: text.to_owned(),
        yaml: true,
    })
}

fn frontmatter(source: &str, slots: &mut Vec<Slot>) -> Result<usize> {
    let mut lines = source.split_inclusive('\n');
    let Some(open) = lines.next().filter(|line| line.trim_end() == "---") else {
        return Ok(0);
    };
    let mut end = open.len();
    let close = lines
        .find(|line| {
            if matches!(line.trim_end(), "---" | "...") {
                true
            } else {
                end += line.len();
                false
            }
        })
        .context("Unclosed Markdown YAML frontmatter.")?;
    let header = &source[open.len()..end];
    let metadata: serde_yaml::Value =
        serde_yaml::from_str(header).context("Malformed Markdown YAML frontmatter")?;
    ensure!(
        metadata.is_null() || metadata.is_mapping(),
        "Markdown frontmatter must be a YAML mapping."
    );
    let mut offset = open.len();
    for line in header.split_inclusive('\n') {
        if let Some(slot) = metadata_slot(line, offset, &metadata) {
            slots.push(slot);
        }
        offset += line.len();
    }
    Ok(end + close.len())
}

// In autolinks the label is itself the destination. Shortcut and collapsed
// references also use their visible text as their lookup identifier.
fn protected_tag(tag: &Tag<'_>) -> bool {
    match tag {
        Tag::Link { link_type, .. } | Tag::Image { link_type, .. } => {
            !matches!(link_type, LinkType::Inline | LinkType::Reference)
        }
        _ => false,
    }
}

fn slots(source: &str) -> Result<Vec<Slot>> {
    ensure!(!source.contains('\0'), "Markdown contains a NUL character.");
    let mut slots = Vec::new();
    let offset = frontmatter(source, &mut slots)?;
    let body = &source[offset..];
    let options = Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut events = Parser::new_ext(body, options).into_offset_iter().peekable();
    let mut protected_depth = 0;
    let mut block = 0;
    let mut run = 0;
    while let Some((event, range)) = events.next() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let content_end = events
                    .by_ref()
                    .take_while(|(event, _)| !matches!(event, Event::End(TagEnd::CodeBlock)))
                    .map(|(_, span)| span.end)
                    .last();
                if matches!(kind, CodeBlockKind::Fenced(_)) {
                    // CommonMark accepts EOF as an implicit closing fence. A site
                    // article requires a real terminator outside the parsed code.
                    let fenced = &body[range.clone()];
                    let opener = fenced.as_bytes()[0];
                    let count = fenced.bytes().take_while(|c| *c == opener).count();
                    let tail = match content_end {
                        Some(end) => &body[end..range.end],
                        None => fenced.split_once('\n').map_or("", |(_, tail)| tail),
                    };
                    let closing = tail.trim_end().trim_start_matches([' ', '\t', '>']);
                    ensure!(
                        closing.len() >= count && closing.bytes().all(|c| c == opener),
                        "Unclosed Markdown code fence at byte {}.",
                        offset + range.start
                    );
                }
            }
            Event::Start(tag) => {
                if protected_depth > 0 || protected_tag(&tag) {
                    protected_depth += 1;
                } else if matches!(
                    tag,
                    Tag::Heading { .. } | Tag::Paragraph | Tag::Item | Tag::TableCell
                ) {
                    block += 1;
                    run = 0;
                }
            }
            Event::End(_) if protected_depth > 0 => protected_depth -= 1,
            Event::Text(_) if protected_depth == 0 => {
                // The parser can split a single text run around punctuation or
                // character entities. Merge adjacent raw spans before assigning IDs.
                let mut end = range.end;
                while let Some((Event::Text(_), next)) = events.peek() {
                    if next.start != end {
                        break;
                    }
                    end = next.end;
                    events.next();
                }
                let raw = &body[range.start..end];
                let text = raw.trim();
                if text.is_empty() {
                    continue;
                }
                let start = offset + range.start + raw.len() - raw.trim_start().len();
                run += 1;
                slots.push(Slot {
                    id: format!("block.{block}.text.{run}"),
                    range: start..start + text.len(),
                    text: text.to_owned(),
                    yaml: false,
                });
            }
            _ => {}
        }
    }
    Ok(slots)
}

pub fn extract(source: &str) -> Result<Vec<Segment>> {
    Ok(slots(source)?
        .into_iter()
        .map(|slot| Segment {
            id: slot.id,
            source_hash: source_hash(&slot.text),
            text: slot.text,
        })
        .collect())
}

/// The immutable gaps include frontmatter keys, routes, destinations, anchors,
/// code, and all Markdown delimiters. Check each separately so literal prose
/// cannot collide with a sentinel used to represent a translatable range.
fn compatible(left: &str, left_slots: &[Slot], right: &str, right_slots: &[Slot]) -> bool {
    if left_slots.len() != right_slots.len() {
        return false;
    }
    let (mut l, mut r) = (0, 0);
    for (a, b) in left_slots.iter().zip(right_slots) {
        if a.id != b.id || left[l..a.range.start] != right[r..b.range.start] {
            return false;
        }
        l = a.range.end;
        r = b.range.end;
    }
    left[l..] == right[r..]
}

fn yaml_text(previous: &str, text: &str) -> Result<String> {
    if previous.starts_with('"') || text.contains(['\n', '\r']) {
        return Ok(serde_json::to_string(text)?);
    }
    if !previous.starts_with('\'') && scalar_range(text, text) == Some(0..text.len()) {
        return Ok(text.to_owned());
    }
    Ok(format!("'{}'", text.replace('\'', "''")))
}

pub fn apply(source: &str, localized: Option<&str>, edits: &[Segment]) -> Result<String> {
    let source_slots = slots(source)?;
    let indices: HashMap<_, _> = source_slots
        .iter()
        .enumerate()
        .map(|(index, slot)| (slot.id.as_str(), index))
        .collect();
    let mut changes = vec![None; source_slots.len()];
    for edit in edits {
        let index = *indices
            .get(edit.id.as_str())
            .with_context(|| format!("Unknown Markdown segment {}.", edit.id))?;
        ensure!(
            changes[index].replace(edit).is_none(),
            "Duplicate Markdown segment {}.",
            edit.id
        );
        ensure!(
            edit.source_hash == source_hash(&source_slots[index].text),
            "Stale source hash for Markdown segment {}.",
            edit.id
        );
    }
    let localized_slots = localized.map(slots).transpose()?;
    let existing = localized.zip(localized_slots.as_deref());
    let existing_template = existing
        .filter(|(target, target_slots)| compatible(source, &source_slots, target, target_slots));
    ensure!(
        existing.is_none() || existing_template.is_some() || changes.iter().all(Option::is_some),
        "Localized Markdown structure differs from the source document. Translate every source segment to refresh it."
    );
    let (target, target_slots) = existing_template.unwrap_or((source, &source_slots));
    let mut output = String::with_capacity(target.len());
    let mut pos = 0;
    for (existing, edit) in target_slots.iter().zip(&changes) {
        output.push_str(&target[pos..existing.range.start]);
        let raw = &target[existing.range.clone()];
        if let Some(edit) = edit {
            if edit.text == existing.text {
                output.push_str(raw);
            } else if existing.yaml {
                output.push_str(&yaml_text(raw, &edit.text)?);
            } else {
                output.push_str(&edit.text);
            }
        } else {
            ensure!(
                existing_template.is_some(),
                "A new localized Markdown document requires every source segment, including {}.",
                existing.id
            );
            output.push_str(raw);
        }
        pos = existing.range.end;
    }
    output.push_str(&target[pos..]);
    let reparsed = slots(&output)?;
    ensure!(
        compatible(target, target_slots, &output, &reparsed),
        "Markdown edit would change protected markup or document structure."
    );
    // Parsing the translated scalar or re-tokenizing adjacent prose must return
    // exactly what the editor supplied. In particular, text cannot inject YAML.
    for ((slot, old), edit) in reparsed.iter().zip(target_slots).zip(changes) {
        ensure!(
            slot.text == edit.map_or(&old.text, |e| &e.text).as_str(),
            "Markdown edit does not round-trip for segment {}.",
            slot.id
        );
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_complete_fresh_edit_can_refresh_a_changed_document_structure() {
        let source = "# Hello {#stable}\n\nRead [the guide](/new).\n";
        let localized = "# Bonjour {#stable}\n\nLisez [le guide](/old).\n";
        let mut edits = extract(source).unwrap();
        for edit in &mut edits {
            edit.text = match edit.text.as_str() {
                "Hello" => "Bonjour".to_owned(),
                "Read" => "Lisez".to_owned(),
                "the guide" => "le guide".to_owned(),
                _ => edit.text.clone(),
            };
        }
        assert!(apply(source, Some(localized), &edits[..1]).is_err());
        assert_eq!(
            apply(source, Some(localized), &edits).unwrap(),
            "# Bonjour {#stable}\n\nLisez [le guide](/new).\n"
        );
    }

    #[test]
    fn edits_only_prose_and_supported_metadata() {
        let source = "---\r\ntitle: 'A # title' # comment\r\ndescription: Hello world\r\nslug: /guide\r\n---\r\n# Getting started {#stable}\r\n\r\nRead [the guide](/path/#here) and `x{y}`.\r\n\r\n~~~rust\r\nconst X: &str = \"{name}\";\r\n~~~  \r\n";
        let mut edits = extract(source).unwrap();
        let texts: Vec<_> = edits.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "A # title",
                "Hello world",
                "Getting started",
                "Read",
                "the guide",
                "and",
                "."
            ]
        );
        edits[0].text = "Le titre d'ici".into();
        edits[1].text = "Lire: ici # maintenant".into();
        edits[2].text = "Démarrage".into();
        edits[4].text = "le guide".into();
        let expected = source
            .replace("'A # title'", "'Le titre d''ici'")
            .replace("Hello world", "'Lire: ici # maintenant'")
            .replace("Getting started", "Démarrage")
            .replace("the guide", "le guide");
        assert_eq!(apply(source, None, &edits).unwrap(), expected);
        assert_eq!(apply(source, Some(&expected), &edits).unwrap(), expected);
        let mut patch = edits[2].clone();
        patch.text = "Introduction".into();
        assert_eq!(
            apply(source, Some(&expected), &[patch]).unwrap(),
            expected.replace("Démarrage", "Introduction")
        );
    }

    #[test]
    fn rejects_missing_stale_unknown_duplicate_and_structural_edits() {
        let source = "# Title {#one}\n\nBody.\n";
        let edits = extract(source).unwrap();
        assert!(apply(source, None, &edits[..1]).is_err());
        assert!(apply(&source.replace("Body", "Changed"), Some(source), &edits).is_err());
        assert!(apply(source, Some(source), &[edits[0].clone(), edits[0].clone()]).is_err());
        let mut unknown = edits[1].clone();
        unknown.id = "no-such-id".into();
        assert!(apply(source, Some(source), &[unknown]).is_err());
        for markup in [
            "[link](dest)",
            "## heading",
            "```",
            "one\n\ntwo",
            "<script>bad</script>",
        ] {
            let mut patch = edits[1].clone();
            patch.text = markup.into();
            assert!(apply(source, Some(source), &[patch]).is_err(), "{markup}");
        }
        assert!(apply(source, Some(&source.replace("#one", "#different")), &[]).is_err());
    }

    #[test]
    fn independent_block_ids_and_hashes_survive_inline_changes() {
        let source = "# Heading\n\nA paragraph.\n\nFinal block.\n";
        let before = extract(source).unwrap();
        let after = extract(&source.replace("A paragraph.", "A *changed* paragraph.")).unwrap();
        assert_eq!(before.last().unwrap().id, after.last().unwrap().id);
        assert_eq!(
            before.last().unwrap().source_hash,
            after.last().unwrap().source_hash
        );
    }

    #[test]
    fn preserves_reference_destinations_and_autolinks() {
        let source = "See [our site][site] and <https://example.org> or [site].\n\n[site]: /here\n";
        let edits = extract(source).unwrap();
        assert_eq!(
            edits.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["See", "our site", "and", "or", "."]
        );
        assert_eq!(apply(source, None, &edits).unwrap(), source);
    }

    #[test]
    fn rejects_unclosed_fences_and_malformed_frontmatter() {
        for malformed in [
            "---\nslug: /here\n# Heading",
            "---\ntitle: [broken\n---\n",
            "~~~\ncode\n",
            "~~~\n    ~~~",
        ] {
            assert!(extract(malformed).is_err(), "{malformed}");
        }
        assert!(extract("> ```\n> code\n> ```\n").is_ok());
    }
}
