use std::collections::BTreeSet;

#[test]
fn chinese_catalog_covers_the_preview() {
    let ui = include_str!("../ui/app.slint");
    let catalog = include_str!("../translations/zh-CN/LC_MESSAGES/velora.po");
    // The preview uses single-line, context-free messages without plural forms.
    let messages: BTreeSet<_> = ui
        .split("@tr(\"")
        .skip(1)
        .map(|entry| entry.split_once("\")").expect("Invalid UI message").0)
        .collect();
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
            assert!(translated.insert(id), "Duplicate translation: {id}");
        }
    }
    assert_eq!(messages, translated);
}
