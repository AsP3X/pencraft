//! Quill's own mark in a document: the `quill` key.
//!
//! A `.pen` file carries the schema version of the program the format comes from, which says nothing about
//! what Quill added to it. The stamp says that: `format`, the number of Quill's own format, and
//! `features`, the names of what the document uses that only Quill draws. A reader that doesn't know the key
//! keeps or drops it; a Quill that reads a higher number or a name it doesn't know can say so.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use crate::model::Document;

/// The number of Quill's own format this version writes. It goes up when a document can hold something an
/// older Quill would draw wrongly or not at all.
pub const FORMAT: u64 = 1;

/// The key older versions stamped documents with.
pub const OLD_KEY: &str = "pencraft"; // Transition (old name): remove in the cleanup release.

/// Something a document can hold that only Quill draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    /// Component states (`states` on a component, `state` on an instance).
    States,
    /// Connector layers.
    Connector,
    /// Materials (`material`: frosted, liquid glass).
    Material,
    /// Masks (`mask`).
    Mask,
    /// Pattern paints.
    Pattern,
    /// Text set on a circle (`onCircle`).
    TextOnCircle,
    /// Text set along a line (`onPath`).
    TextOnPath,
}

impl Feature {
    /// Every feature, in the order their names sort.
    pub const ALL: [Feature; 7] =
        [Feature::States, Feature::Connector, Feature::Material, Feature::Mask, Feature::Pattern, Feature::TextOnCircle, Feature::TextOnPath];

    /// The name the stamp lists it by.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Feature::States => "componentStates",
            Feature::Connector => "connector",
            Feature::Material => "material",
            Feature::Mask => "mask",
            Feature::Pattern => "patternPaint",
            Feature::TextOnCircle => "textOnCircle",
            Feature::TextOnPath => "textOnPath",
        }
    }

    /// What a sentence calls it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Feature::States => "component states",
            Feature::Connector => "connectors",
            Feature::Material => "materials",
            Feature::Mask => "masks",
            Feature::Pattern => "pattern fills",
            Feature::TextOnCircle => "text on a circle",
            Feature::TextOnPath => "text along a line",
        }
    }

    fn named(name: &str) -> Option<Feature> {
        Feature::ALL.into_iter().find(|feature| feature.name() == name)
    }
}

/// What of a document's stamp this version doesn't know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    /// The format number, when it is higher than [`FORMAT`].
    pub format: Option<u64>,
    /// The listed features this version has no name for.
    pub features: Vec<String>,
}

/// The features `doc` uses, found in its layers and in what instances override.
// Human: read from the document as JSON, so a mask or a material an instance overrides counts like one on a
// layer, and so does one inside a kind of layer this version doesn't know.
#[must_use]
pub fn features(doc: &Document) -> Vec<Feature> {
    let mut found = BTreeSet::new();
    if let Ok(layers) = serde_json::to_value(&doc.children) {
        look(&layers, &mut found);
    }
    found.into_iter().collect()
}

fn look(value: &Value, found: &mut BTreeSet<Feature>) {
    match value {
        Value::Object(object) => {
            let kind = object.get("type").and_then(Value::as_str);
            let set = |key: &str| object.get(key).is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)));
            let uses = [
                (Feature::States, object.get("states").is_some_and(Value::is_object) || (kind == Some("ref") && set("state"))),
                (Feature::Connector, kind == Some("connector")),
                (Feature::Material, set("material")),
                (Feature::Mask, set("mask")),
                (Feature::Pattern, kind == Some("pattern")),
                (Feature::TextOnCircle, set("onCircle")),
                (Feature::TextOnPath, set("onPath")),
            ];
            found.extend(uses.into_iter().filter(|(_, used)| *used).map(|(feature, _)| feature));
            object.values().for_each(|inner| look(inner, found));
        }
        Value::Array(list) => list.iter().for_each(|inner| look(inner, found)),
        _ => {}
    }
}

/// Moves a stamp under the old key to `quill`, once the document is read.
// Human: if the document has both keys, the one under `quill` wins and the old one is dropped. `old_stamp`
// says the file had the old key, so it is written anew on the next save.
pub fn settle(doc: &mut Document) {
    // Transition (old name): remove in the cleanup release.
    if let Some(old) = doc.extra.remove(OLD_KEY) {
        if doc.quill.is_none() {
            doc.quill = Some(old);
        }
        doc.old_stamp = true;
    }
}

/// The names the stamp of `doc` lists.
fn listed(doc: &Document) -> Vec<&str> {
    let list = doc.quill.as_ref().and_then(|stamp| stamp.get("features")).and_then(Value::as_array);
    list.map(|list| list.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
}

/// The format number the stamp of `doc` says, if it has one.
fn format_of(doc: &Document) -> Option<u64> {
    doc.quill.as_ref().and_then(|stamp| stamp.get("format")).and_then(Value::as_u64)
}

/// What the stamp of `doc` says that this version doesn't know: a higher format number, or features without a
/// name here. `None` for a document this version knows all of, and for one without a stamp.
#[must_use]
pub fn newer(doc: &Document) -> Option<Newer> {
    let format = format_of(doc).filter(|format| *format > FORMAT);
    let features: Vec<String> = listed(doc).into_iter().filter(|name| Feature::named(name).is_none()).map(str::to_owned).collect();
    (format.is_some() || !features.is_empty()).then_some(Newer { format, features })
}

/// Stamps `doc` as this version writes it: the format number (a higher one it came with stays) and the
/// features it uses, by name in order; the list is left out when there are none.
// Human: a feature the stamp listed that this version has no name for stays listed: what it stands for is in
// keys this version keeps without reading, so it is still in the document. Keys of the stamp this version
// doesn't know are kept after its own.
pub fn apply(doc: &mut Document) {
    let mut names: BTreeSet<String> = features(doc).into_iter().map(|feature| feature.name().to_owned()).collect();
    names.extend(listed(doc).into_iter().filter(|name| Feature::named(name).is_none()).map(str::to_owned));
    let mut stamp = Map::new();
    stamp.insert("format".to_owned(), Value::from(format_of(doc).map_or(FORMAT, |format| format.max(FORMAT))));
    if !names.is_empty() {
        stamp.insert("features".to_owned(), Value::from(names.into_iter().collect::<Vec<_>>()));
    }
    if let Some(Value::Object(old)) = doc.quill.take() {
        stamp.extend(old.into_iter().filter(|(key, _)| key != "format" && key != "features"));
    }
    doc.quill = Some(Value::Object(stamp));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{read, write};

    const USES_ALL: &str = r##"{"version":"2.22","children":[
        {"type":"frame","id":"card","reusable":true,"states":{"hover":{"fill":"#fff"}},"material":"frosted","children":[
            {"type":"rectangle","id":"cut","mask":true,"fill":{"type":"pattern","shape":"dots"}},
            {"type":"text","id":"round","onCircle":"top"},
            {"type":"text","id":"along","onPath":"M0 0L10 0"}]},
        {"type":"ref","id":"one","ref":"card","state":"hover"},
        {"type":"connector","id":"wire","from":"card","to":"one"}]}"##;

    #[test]
    fn every_feature_is_found_and_a_plain_document_has_none() {
        assert_eq!(features(&read(USES_ALL).unwrap()), Feature::ALL);
        let plain = r##"{"version":"2.22","children":[{"type":"rectangle","id":"a","mask":false,"fill":"#fff"},{"type":"text","id":"t","content":"mask material connector"}]}"##;
        assert_eq!(features(&read(plain).unwrap()), []);
    }

    #[test]
    fn a_feature_an_instance_overrides_counts() {
        let text = r#"{"version":"2.22","children":[{"type":"ref","id":"i","ref":"c","descendants":{"box":{"material":{"type":"liquid_glass"}}}}]}"#;
        assert_eq!(features(&read(text).unwrap()), [Feature::Material]);
    }

    #[test]
    fn the_stamp_comes_after_the_version_and_a_second_stamp_changes_nothing() {
        let mut doc = read(r#"{"version":"2.22","children":[{"type":"connector","id":"w"},{"type":"rectangle","id":"m","mask":true}]}"#).unwrap();
        apply(&mut doc);
        let written = write(&doc).unwrap();
        assert!(written.starts_with("{\n  \"version\": \"2.22\",\n  \"quill\": {\n    \"format\": 1,\n    \"features\": [\n      \"connector\",\n      \"mask\"\n    ]\n  },\n  \"children\""));
        let mut again = read(&written).unwrap();
        assert_eq!(newer(&again), None);
        apply(&mut again);
        assert_eq!(write(&again).unwrap(), written);
        let mut plain = read(r#"{"version":"2.22","children":[]}"#).unwrap();
        apply(&mut plain);
        assert_eq!(write(&plain).unwrap(), "{\n  \"version\": \"2.22\",\n  \"quill\": {\n    \"format\": 1\n  },\n  \"children\": []\n}");
    }

    #[test]
    fn what_a_newer_quill_wrote_is_told_and_kept() {
        let text = r#"{"version":"2.30","quill":{"format":3,"features":["hologram","mask"],"by":"9.0"},"children":[]}"#;
        let mut doc = read(text).unwrap();
        assert_eq!(newer(&doc), Some(Newer { format: Some(3), features: vec!["hologram".to_owned()] }));
        apply(&mut doc);
        // The mask is gone from the layers, so it leaves the list; the unknown name, the number and the key stay.
        assert_eq!(doc.quill, Some(serde_json::json!({ "format": 3, "features": ["hologram"], "by": "9.0" })));
        // A stamp that isn't an object is replaced, not a reason to refuse the file.
        let mut odd = read(r#"{"version":"2.22","quill":"yes","children":[]}"#).unwrap();
        assert_eq!(newer(&odd), None);
        apply(&mut odd);
        assert_eq!(doc.quill.as_ref().map(Value::is_object), Some(true));
        assert_eq!(odd.quill, Some(serde_json::json!({ "format": 1 })));
    }

    fn with_old_key(stamp: &str) -> String {
        format!(r#"{{"version":"2.22","{OLD_KEY}":{stamp},"children":[]}}"#)
    }

    #[test]
    fn old_key_is_read_as_the_stamp() {
        let doc = read(&with_old_key(r#"{"format":1,"features":["mask"]}"#)).unwrap();
        assert!(doc.quill.is_some() && doc.old_stamp);
        assert!(newer(&doc).is_none());
    }

    #[test]
    fn written_stamp_uses_new_key_only() {
        let mut doc = read(&with_old_key(r#"{"format":1}"#)).unwrap();
        apply(&mut doc);
        let written = write(&doc).unwrap();
        assert!(written.contains("\"quill\": {") && !written.contains(OLD_KEY), "{written}");
    }

    #[test]
    fn both_keys_new_one_wins() {
        let text = format!(r#"{{"version":"2.22","quill":{{"format":1}},"{OLD_KEY}":{{"format":9}},"children":[]}}"#);
        let doc = read(&text).unwrap();
        assert_eq!(format_of(&doc), Some(1));
        assert!(doc.old_stamp);
        assert!(!write(&doc).unwrap().contains(OLD_KEY));
    }

    #[test]
    fn newer_format_under_old_key_is_still_noticed() {
        let doc = read(&with_old_key(r#"{"format":3}"#)).unwrap();
        assert_eq!(newer(&doc).unwrap().format, Some(3));
    }

    #[test]
    fn old_key_goes_through_binary_and_comes_out_new() {
        let mut doc = read(&with_old_key(r#"{"format":1,"features":["mask"]}"#)).unwrap();
        apply(&mut doc);
        let back = crate::binary::read(&crate::binary::write(&doc).unwrap()).unwrap();
        assert!(back.quill.is_some() && !back.old_stamp && !back.extra.contains_key(OLD_KEY));
        // A binary file that still has the old key is settled too.
        let value: Value = serde_json::from_str(&with_old_key(r#"{"format":3}"#)).unwrap();
        let old = crate::binary::read(&crate::binary::write_value(&value).unwrap()).unwrap();
        assert!(old.old_stamp && newer(&old).unwrap().format == Some(3));
        assert!(!write(&old).unwrap().contains(OLD_KEY));
    }
}
