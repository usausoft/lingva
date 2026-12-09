//! Codecs for local translation dictionaries.
//!
//! JSON, YAML, and TOML preserve the nested dictionary shape, including variant
//! arrays. XML and CSV use dotted keys and string values. Reads treat missing
//! locale files as empty and reject duplicate keys in flat formats before any
//! merge. Encoders return deterministic bytes and leave persistence to callers.
//! XML accepts only built-in entities and numeric references, with no DTDs or
//! external resolution. Markdown documents are handled by their own codec.

use anyhow::{Context, Result, bail, ensure};
use quick_xml::{
    Reader, Writer,
    escape::{escape, resolve_xml_entity},
    events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::local::{self, Dictionary};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationFormat {
    #[default]
    Json,
    Yaml,
    Toml,
    Xml,
    Csv,
    Markdown,
}

/// Decode the same bytes the transaction will later check for concurrent edits.
pub fn decode_dictionary(format: TranslationFormat, bytes: &[u8]) -> Result<Dictionary> {
    let source = std::str::from_utf8(bytes)?;
    match format {
        TranslationFormat::Json => {
            // The mapping visitor rejects repeated object keys at every depth.
            let value: serde_yaml::Value = serde_json::from_str(source)?;
            Ok(serde_yaml::from_value(value)?)
        }
        TranslationFormat::Yaml => {
            let value: serde_yaml::Value = serde_yaml::from_str(source)?;
            Ok(serde_yaml::from_value(value)?)
        }
        TranslationFormat::Toml => Ok(toml::from_str(source)?),
        TranslationFormat::Xml => read_xml(source),
        TranslationFormat::Csv => read_csv(source),
        TranslationFormat::Markdown => bail!("Markdown translations are documents."),
    }
}

/// Encode a locale without touching its destination.
pub fn dictionary_bytes(format: TranslationFormat, dictionary: &Dictionary) -> Result<Vec<u8>> {
    match format {
        TranslationFormat::Json => local::dictionary_bytes(dictionary),
        TranslationFormat::Yaml => {
            Ok(serde_yaml::to_string(&local::sort_object(dictionary))?.into_bytes())
        }
        TranslationFormat::Toml => {
            let dictionary = local::sort_object(dictionary);
            let source = toml::to_string_pretty(&dictionary)?;
            // TOML can omit values such as null when converting a JSON map.
            ensure!(
                toml::from_str::<Dictionary>(&source)? == dictionary,
                "TOML cannot represent all values in the translation dictionary."
            );
            Ok(source.into_bytes())
        }
        TranslationFormat::Xml => write_xml(dictionary),
        TranslationFormat::Csv => write_csv(dictionary),
        TranslationFormat::Markdown => bail!("Markdown translations are documents."),
    }
}

const CSV_HEADER: [&str; 2] = ["key", "value"];

fn read_csv(source: &str) -> Result<Dictionary> {
    let mut reader = csv::Reader::from_reader(source.as_bytes());
    ensure!(
        reader.headers()?.iter().eq(CSV_HEADER),
        "CSV translation files require a key,value header."
    );
    let mut dictionary = Dictionary::new();
    for record in reader.records() {
        let record = record?;
        insert_flat_string(&mut dictionary, record[0].to_owned(), record[1].to_owned())?;
    }
    Ok(dictionary)
}

fn write_csv(dictionary: &Dictionary) -> Result<Vec<u8>> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(CSV_HEADER)?;
    for (key, value) in local::flatten(dictionary)? {
        let text = string_value("CSV", &key, &value)?;
        writer.write_record([key.as_str(), text])?;
    }
    Ok(writer.into_inner()?)
}

fn read_xml(source: &str) -> Result<Dictionary> {
    ensure!(source.chars().all(xml_character), "Invalid XML character.");

    let mut reader = Reader::from_str(source);
    reader.config_mut().check_comments = true;
    reader.config_mut().expand_empty_elements = true;

    let mut dictionary = None;
    loop {
        let position = reader.buffer_position();
        match reader.read_event()? {
            Event::Decl(decl) if position == 0 => check_xml_declaration(&decl)?,
            Event::Start(tag) if dictionary.is_none() && tag.name().as_ref() == b"resources" => {
                ensure!(
                    tag.attributes().next().is_none(),
                    "The XML resources element cannot have attributes."
                );
                dictionary = Some(read_xml_entries(&mut reader)?);
            }
            Event::Text(text) if xml_whitespace(&text) => {}
            Event::Comment(_) => {}
            Event::DocType(_) => bail!("XML translation files cannot declare a DTD."),
            Event::Eof => {
                return dictionary.context("XML translation files require a resources element.");
            }
            _ => bail!("Expected one resources element in the XML translation file."),
        }
    }
}

fn check_xml_declaration(decl: &BytesDecl<'_>) -> Result<()> {
    let content = std::str::from_utf8(decl)?;
    let declaration = BytesStart::from_content(content, 3);
    let mut attributes = declaration.attributes().peekable();
    let version = attributes
        .next()
        .transpose()?
        .context("XML version is required.")?;
    ensure!(
        version.key.as_ref() == b"version" && version.value.as_ref() == b"1.0",
        "XML translations require XML 1.0."
    );
    if attributes
        .peek()
        .is_some_and(|attr| matches!(attr, Ok(attr) if attr.key.as_ref() == b"encoding"))
    {
        let encoding = attributes
            .next()
            .transpose()?
            .context("XML encoding is required.")?;
        ensure!(
            encoding.value.eq_ignore_ascii_case(b"UTF-8"),
            "XML translations require UTF-8."
        );
    }
    if let Some(standalone) = attributes.next().transpose()? {
        ensure!(
            standalone.key.as_ref() == b"standalone"
                && matches!(standalone.value.as_ref(), b"yes" | b"no"),
            "Invalid XML declaration."
        );
    }
    ensure!(attributes.next().is_none(), "Invalid XML declaration.");
    Ok(())
}

fn read_xml_entries(reader: &mut Reader<&[u8]>) -> Result<Dictionary> {
    let mut dictionary = Dictionary::new();
    loop {
        match reader.read_event()? {
            Event::Start(tag) if tag.name().as_ref() == b"string" => {
                let mut attributes = tag.attributes();
                let name = attributes
                    .next()
                    .transpose()?
                    .context("XML strings need a name attribute.")?;
                ensure!(
                    name.key.as_ref() == b"name" && attributes.next().is_none(),
                    "The XML string element requires exactly one name attribute."
                );
                let key = name
                    .decode_and_unescape_value_with(reader.decoder(), resolve_xml_entity)?
                    .into_owned();
                let value = read_xml_string(reader)?;
                insert_flat_string(&mut dictionary, key, value)?;
            }
            Event::End(tag) if tag.name().as_ref() == b"resources" => return Ok(dictionary),
            Event::Text(text) if xml_whitespace(&text) => {}
            Event::Comment(_) => {}
            _ => bail!(
                "Expected a string element or closing resources tag in the XML translation file."
            ),
        }
    }
}

fn read_xml_string(reader: &mut Reader<&[u8]>) -> Result<String> {
    let mut value = String::new();
    loop {
        match reader.read_event()? {
            Event::Text(text) => {
                let text = text.xml10_content()?;
                ensure!(!text.contains("]]>"), "Invalid XML string content.");
                value.push_str(&text);
            }
            Event::CData(text) => value.push_str(&text.xml10_content()?),
            Event::GeneralRef(reference) => {
                if let Some(character) = reference.resolve_char_ref()? {
                    ensure!(xml_character(character), "Invalid XML character reference.");
                    value.push(character);
                } else {
                    let name = reference.decode()?;
                    let entity = resolve_xml_entity(&name)
                        .with_context(|| format!("Unknown XML entity &{name};."))?;
                    value.push_str(entity);
                }
            }
            Event::End(tag) if tag.name().as_ref() == b"string" => return Ok(value),
            Event::Comment(_) => {}
            _ => bail!("XML strings must contain only text."),
        }
    }
}

fn write_xml(dictionary: &Dictionary) -> Result<Vec<u8>> {
    let mut writer = Writer::new_with_indent(Vec::new(), b' ', 2);
    writer.write_event(Event::Start(BytesStart::new("resources")))?;
    for (key, value) in local::flatten(dictionary)? {
        let text = string_value("XML", &key, &value)?;
        ensure!(
            text.chars().all(xml_character),
            "Lingva translation \"{key}\" contains an invalid XML character."
        );
        // XML parsers normalize literal CR, including CRLF. A reference keeps
        // the intended character when the translations are read back.
        let escaped = escape(text).replace('\r', "&#13;");
        writer
            .create_element("string")
            .with_attribute(("name", key.as_str()))
            .write_text_content(BytesText::from_escaped(escaped))?;
    }
    writer.write_event(Event::End(BytesEnd::new("resources")))?;
    let mut bytes = writer.into_inner();
    bytes.push(b'\n');
    Ok(bytes)
}

fn xml_character(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'
    )
}

fn xml_whitespace(text: &[u8]) -> bool {
    text.iter()
        .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
}

fn insert_flat_string(dictionary: &mut Dictionary, key: String, value: String) -> Result<()> {
    local::validate_key(&key)?;
    ensure!(
        !dictionary.contains_key(&key),
        "Duplicate translation key \"{key}\"."
    );
    dictionary.insert(key, Value::String(value));
    Ok(())
}

fn string_value<'a>(format: &str, key: &str, value: &'a Value) -> Result<&'a str> {
    value
        .as_str()
        .with_context(|| format!("{format} translation \"{key}\" must be a string."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn xml_round_trip_keeps_translation_whitespace_and_escapes() {
        let dictionary = read_xml(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<resources><!-- note --><string name="app&#46;title">A &amp; B &lt; C &#13;&#10; 🤍 <![CDATA[<3]]></string>
<string name="empty"/></resources>"#,
        )
        .unwrap();
        assert_eq!(dictionary["app.title"], "A & B < C \r\n 🤍 <3");
        assert_eq!(dictionary["empty"], "");
        let encoded = dictionary_bytes(TranslationFormat::Xml, &dictionary).unwrap();
        let encoded = std::str::from_utf8(&encoded).unwrap();
        assert!(encoded.contains("A &amp; B &lt; C &#13;\n 🤍 &lt;3"));
        assert_eq!(read_xml(encoded).unwrap(), dictionary);
    }

    #[test]
    fn xml_rejects_unsupported_and_invalid_inputs() {
        for source in [
            "<!DOCTYPE resources SYSTEM 'file:///unused'><resources/>",
            "<resources><string name='x'>&missing;</string></resources>",
            "<resources><string name='x'>&#1;</string></resources>",
            "<resources><string name='x'>\u{0}</string></resources>",
            "<resources><string name='x'>A & B</string></resources>",
            "<resources><string name='x'>A ]]> B</string></resources>",
            "<resources><string name='x'><b>B</b></string></resources>",
            "<resources><string name='x' name='y'/></resources>",
            "<resources><string name='x'/><string name='x'/></resources>",
            "<resources/><resources/>",
            "<?xml version='1.0' encoding='UTF-16'?><resources/>",
        ] {
            assert!(read_xml(source).is_err(), "{source}");
        }
        let dictionary = json!({"x": "bad\u{0}"}).as_object().unwrap().clone();
        assert!(dictionary_bytes(TranslationFormat::Xml, &dictionary).is_err());
    }

    #[test]
    fn csv_reads_and_writes_quoted_values() {
        let source = "key,value\napp.title,\"A, \"\"B\"\"\nC\"\nempty,\n";
        let dictionary = read_csv(source).unwrap();
        assert_eq!(dictionary["app.title"], "A, \"B\"\nC");
        assert_eq!(dictionary["empty"], "");
        assert_eq!(
            dictionary_bytes(TranslationFormat::Csv, &dictionary).unwrap(),
            source.as_bytes()
        );
    }

    #[test]
    fn csv_requires_two_columns_and_unique_keys() {
        for source in [
            "value,key\na,x\n",
            "key,value\nx\n",
            "key,value\nx,x,x\n",
            "key,value\nx,a\nx,b\n",
        ] {
            assert!(read_csv(source).is_err(), "{source}");
        }
    }

    #[test]
    fn nested_formats_preserve_structured_variants() {
        let dictionary = json!({
            "app": {
                "title": "Welcome",
                "greeting": [
                    {"id": "neutral", "text": "Hi", "context": "panel"},
                    {"id": "formal", "text": "Good morning", "tone": "formal"}
                ]
            }
        })
        .as_object()
        .unwrap()
        .clone();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("en");
        for format in [TranslationFormat::Yaml, TranslationFormat::Toml] {
            std::fs::write(&path, dictionary_bytes(format, &dictionary).unwrap()).unwrap();
            assert_eq!(
                decode_dictionary(format, &std::fs::read(&path).unwrap()).unwrap(),
                dictionary
            );
        }
    }
}
#[test]
fn structured_dictionaries_reject_duplicate_leaves() {
    assert!(
        decode_dictionary(
            TranslationFormat::Json,
            br#"{"one":{"name":"A","name":"B"}}"#
        )
        .is_err()
    );
    assert!(decode_dictionary(TranslationFormat::Yaml, b"one:\n  name: A\n  name: B\n").is_err());
}
