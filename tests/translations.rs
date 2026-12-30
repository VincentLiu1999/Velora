use std::{collections::BTreeSet, fs, path::Path};

fn collect_messages(directory: &Path, messages: &mut BTreeSet<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_messages(&path, messages);
        } else if path.extension().is_some_and(|ext| ext == "slint") {
            let ui = fs::read_to_string(&path).unwrap();
            // The preview uses single-line, context-free messages without plurals.
            for entry in ui.split("@tr").skip(1) {
                let id = entry
                    .trim_start()
                    .strip_prefix("(\"")
                    .and_then(|s| s.split_once("\")"))
                    .unwrap_or_else(|| panic!("Unsupported translation in {}", path.display()))
                    .0;
                assert!(!id.is_empty() && !id.contains(['\n', '"']));
                messages.insert(id.to_owned());
            }
        }
    }
}

#[test]
fn chinese_catalog_covers_the_preview() {
    let catalog = include_str!("../translations/zh-CN/LC_MESSAGES/velora.po");
    let mut messages = BTreeSet::new();
    collect_messages(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("ui"),
        &mut messages,
    );
    assert!(!messages.is_empty());
    let mut translated = BTreeSet::new();
    let mut lines = catalog.lines();
    while let Some(line) = lines.next() {
        if let Some(id) = line
            .strip_prefix("msgid \"")
            .and_then(|s| s.strip_suffix('"'))
            && !id.is_empty()
        {
            let value = lines
                .next()
                .and_then(|s| s.strip_prefix("msgstr \""))
                .and_then(|s| s.strip_suffix('"'))
                .expect("Expected a single-line translation");
            assert!(!value.trim().is_empty(), "Missing translation: {id}");
            assert!(
                translated.insert(id.to_owned()),
                "Duplicate translation: {id}"
            );
        }
    }
    assert_eq!(messages, translated);
}
