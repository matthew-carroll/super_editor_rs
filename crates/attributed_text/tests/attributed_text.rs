//! Integration tests for [`AttributedText`], UTF-8/UTF-16/`char` conversions,
//! inline placeholders, builder API, and structural editing.

use std::borrow::Cow;

use attributed_text::{
    AddAttributionOptions, AttributedSpans, AttributedText, AttributedTextError, Attribution,
    AttributionData, AttributionSpan, MultiAttributionSpan, PLACEHOLDER_CHAR, PLACEHOLDER_UTF8_LEN,
    Placeholder, TextElement,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Link(&'static str);

impl AttributionData for Link {
    fn id(&self) -> &'static str {
        "link"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mention {
    handle: &'static str,
}

fn bold() -> Attribution {
    Attribution::named("bold")
}

fn italics() -> Attribution {
    Attribution::named("italics")
}

fn link(url: &'static str) -> Attribution {
    Attribution::new(Link(url))
}

#[test]
fn utf8_utf16_and_char_conversions_with_multibyte_and_placeholders() {
    // Layout:
    //   "A"       : 1 UTF-8 byte  (0..1),   1 char (0..1), 1 UTF-16 (0..1)
    //   "é"       : 2 UTF-8 bytes (1..3),   1 char (1..2), 1 UTF-16 (1..2)
    //   "中"      : 3 UTF-8 bytes (3..6),   1 char (2..3), 1 UTF-16 (2..3)
    //   "🦀"      : 4 UTF-8 bytes (6..10),  1 char (3..4), 2 UTF-16 (3..5)
    //   [mention] : 3 UTF-8 bytes (10..13), 1 char (4..5), 1 UTF-16 (5..6)
    //   "!"       : 1 UTF-8 byte  (13..14), 1 char (5..6), 1 UTF-16 (6..7)
    let mention = Placeholder::new(Mention { handle: "@matt" });
    let text = AttributedText::builder()
        .push_str("Aé中🦀")
        .push_placeholder(mention.clone(), [bold()])
        .unwrap()
        .push_str("!")
        .build();

    assert_eq!(text.byte_len(), 14);
    assert_eq!(text.char_len(), 6);
    assert_eq!(text.utf16_len(), 7);
    assert_eq!(text.to_plain_text(), "Aé中🦀!");
    assert_eq!(
        text.to_plain_text_with_replacement("[@matt]"),
        "Aé中🦀[@matt]!"
    );
    assert_eq!(
        text.as_str_with_placeholders(),
        format!("Aé中🦀{PLACEHOLDER_CHAR}!")
    );

    let expected_mappings = [
        (0, 0, 0),
        (1, 1, 1),
        (3, 2, 2),
        (6, 3, 3),
        (10, 4, 5),
        (13, 5, 6),
        (14, 6, 7),
    ];

    for (utf8, char_idx, utf16) in expected_mappings {
        assert_eq!(text.utf8_to_utf16(utf8), Ok(utf16));
        assert_eq!(text.utf16_to_utf8(utf16), Ok(utf8));
        assert_eq!(text.utf8_to_char(utf8), Ok(char_idx));
        assert_eq!(text.char_to_utf8(char_idx), Ok(utf8));
    }

    // Range round-trips around the 4-byte emoji + placeholder.
    assert_eq!(text.utf8_range_to_utf16(6..13), Ok(3..6));
    assert_eq!(text.utf16_range_to_utf8(3..6), Ok(6..13));
    assert_eq!(text.utf8_range_to_char(6..13), Ok(3..5));
    assert_eq!(text.char_range_to_utf8(3..5), Ok(6..13));

    // Invalid UTF-8 boundary (middle of "é", "🦀", or placeholder).
    assert_eq!(
        text.utf8_to_utf16(2),
        Err(AttributedTextError::InvalidUtf8Boundary { offset: 2 })
    );
    assert_eq!(
        text.utf8_to_char(7),
        Err(AttributedTextError::InvalidUtf8Boundary { offset: 7 })
    );
    assert_eq!(
        text.add_attribution(italics(), 0..7),
        Err(AttributedTextError::InvalidUtf8Boundary { offset: 7 })
    );

    // Invalid UTF-16 offset: middle of "🦀" surrogate pair (UTF-16 offset 4).
    assert_eq!(
        text.utf16_to_utf8(4),
        Err(AttributedTextError::InvalidUtf16Offset {
            offset: 4,
            utf16_len: 7
        })
    );
    // Out-of-bounds offsets.
    assert_eq!(
        text.utf8_to_utf16(15),
        Err(AttributedTextError::OffsetOutOfBounds {
            offset: 15,
            len: 14
        })
    );
    assert_eq!(
        text.utf16_to_utf8(8),
        Err(AttributedTextError::InvalidUtf16Offset {
            offset: 8,
            utf16_len: 7
        })
    );
    assert_eq!(
        text.char_to_utf8(7),
        Err(AttributedTextError::InvalidCharOffset {
            offset: 7,
            char_len: 6
        })
    );

    // Element inspection.
    assert_eq!(text.element_at(0), Ok(TextElement::Char('A')));
    assert_eq!(text.element_at(6), Ok(TextElement::Char('🦀')));
    assert_eq!(text.element_at(10), Ok(TextElement::Placeholder(&mention)));
    assert_eq!(text.element_at(13), Ok(TextElement::Char('!')));
    assert_eq!(
        text.element_at(14),
        Err(AttributedTextError::OffsetOutOfBounds {
            offset: 14,
            len: 14
        })
    );
}

#[test]
fn to_plain_text_borrows_without_allocating_when_no_placeholders() {
    let text = AttributedText::new("Zero copy plain text");
    assert!(matches!(
        text.to_plain_text(),
        Cow::Borrowed("Zero copy plain text")
    ));
    assert_eq!(text.to_string(), "Zero copy plain text");
}

#[test]
fn with_spans_validates_bounds_and_utf8_boundaries() {
    let bad_bounds = AttributedSpans::new()
        .add_attribution(bold(), 0..10)
        .unwrap();
    assert_eq!(
        AttributedText::with_spans("hi", bad_bounds),
        Err(AttributedTextError::InvalidRange {
            range: 0..10,
            len: Some(2)
        })
    );

    let bad_utf8 = AttributedSpans::new()
        .add_attribution(bold(), 0..2)
        .unwrap();
    assert_eq!(
        AttributedText::with_spans("🦀", bad_utf8),
        Err(AttributedTextError::InvalidUtf8Boundary { offset: 2 })
    );

    let good = AttributedSpans::new()
        .add_attribution(bold(), 0..4)
        .unwrap();
    let text = AttributedText::with_spans("🦀", good).unwrap();
    assert!(text.has_attribution_at(0, &bold()));
}

#[test]
fn insert_str_splits_or_merges_existing_spans_cleanly() {
    // Inserting with the same attribution merges across the insertion point.
    let base = AttributedText::new("Hello world")
        .add_attribution(bold(), 0..11)
        .unwrap();
    let merged = base.insert_str(5, " BIG", &[bold()]).unwrap();
    assert_eq!(merged.to_plain_text(), "Hello BIG world");
    assert_eq!(
        merged.spans().spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..15)]
    );

    // Inserting plain text (no attributions) splits the surrounding bold span.
    let split = base.insert_str(5, " plain", &[]).unwrap();
    assert_eq!(split.to_plain_text(), "Hello plain world");
    assert_eq!(
        split.spans().spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..5),
            AttributionSpan::new(bold(), 11..17)
        ]
    );
    // Original text remains unchanged.
    assert_eq!(base.to_plain_text(), "Hello world");
    assert_eq!(
        base.spans().spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..11)]
    );

    // Conflicting apply_attributions fails with document-relative range.
    let err = split
        .insert_str(5, "!", &[link("A"), link("B")])
        .unwrap_err();
    assert_eq!(
        err,
        AttributedTextError::ConflictingAttribution {
            existing: link("A"),
            new: link("B"),
            conflict_range: 5..6,
        }
    );
}

#[test]
fn insert_attributed_text_inside_same_id_span_does_not_conflict() {
    let base = AttributedText::new("Hello world")
        .add_attribution(link("https://a.example"), 0..11)
        .unwrap();

    let inserted = AttributedText::new(" RUST")
        .add_attribution(link("https://b.example"), 1..5)
        .unwrap();

    let combined = base.insert(5, &inserted).unwrap();
    assert_eq!(combined.to_plain_text(), "Hello RUST world");
    assert_eq!(
        combined.spans().spans_for_id("link"),
        &[
            AttributionSpan::new(link("https://a.example"), 0..5),
            AttributionSpan::new(link("https://b.example"), 6..10),
            AttributionSpan::new(link("https://a.example"), 10..16),
        ]
    );
    // Neither operand was mutated.
    assert_eq!(base.to_plain_text(), "Hello world");
    assert_eq!(inserted.to_plain_text(), " RUST");
}

#[test]
fn structural_edits_preserve_placeholders_and_spans() {
    let m1 = Placeholder::new(Mention { handle: "@alice" });
    let m2 = Placeholder::new(Mention { handle: "@bob" });

    // "Hi [m1] and [m2]!"
    // offsets: "Hi " (0..3), m1 (3..6), " and " (6..11), m2 (11..14), "!" (14..15)
    let initial = AttributedText::builder()
        .push_str("Hi ")
        .push_placeholder(m1.clone(), [bold()])
        .unwrap()
        .push_str(" and ")
        .push_placeholder(m2.clone(), [italics()])
        .unwrap()
        .push_str("!")
        .build();

    assert_eq!(initial.placeholder_at(3), Some(&m1));
    assert_eq!(initial.placeholder_at(11), Some(&m2));

    // Insert "there " at byte 3 (before m1) shifts both placeholders by +6.
    let with_there = initial.insert_str(3, "there ", &[]).unwrap();
    assert_eq!(with_there.to_plain_text(), "Hi there  and !");
    assert_eq!(with_there.placeholder_at(9), Some(&m1));
    assert_eq!(with_there.placeholder_at(17), Some(&m2));
    assert_eq!(
        with_there.spans().spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 9..12)]
    );
    assert_eq!(
        with_there.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 17..20)]
    );

    // copy_range spanning from m1 through m2 rebases placeholders & spans cleanly.
    let slice = with_there.copy_range(9..20).unwrap();
    assert_eq!(slice.to_plain_text(), " and ");
    assert_eq!(slice.placeholder_at(0), Some(&m1));
    assert_eq!(slice.placeholder_at(8), Some(&m2));
    assert_eq!(
        slice.spans().spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..3)]
    );
    assert_eq!(
        slice.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 8..11)]
    );

    // Removing "there [m1] and " (3..17) drops m1 and shifts m2 down to offset 3.
    let removed = with_there.remove_range(3..17).unwrap();
    assert_eq!(removed.to_plain_text(), "Hi !");
    assert_eq!(removed.placeholders().len(), 1);
    assert_eq!(removed.placeholder_at(3), Some(&m2));
    assert_eq!(removed.spans().spans_for_id("bold"), []);
    assert_eq!(
        removed.spans().spans_for_id("italics"),
        &[AttributionSpan::new(
            italics(),
            3..(3 + PLACEHOLDER_UTF8_LEN)
        )]
    );

    // Replace m2 (3..6) with attributed "everyone".
    let replacement = AttributedText::builder()
        .push_attributed("everyone", [bold()])
        .unwrap()
        .build();
    let replaced = removed.replace_range(3..6, &replacement).unwrap();
    assert_eq!(replaced.to_plain_text(), "Hi everyone!");
    assert!(!replaced.has_placeholders());
    assert_eq!(
        replaced.collapse_spans(),
        vec![
            MultiAttributionSpan::new(vec![], 0..3),
            MultiAttributionSpan::new(vec![bold()], 3..11),
            MultiAttributionSpan::new(vec![], 11..12),
        ]
    );

    // Earlier snapshots remain intact.
    assert_eq!(initial.to_plain_text(), "Hi  and !");
    assert_eq!(initial.placeholders().len(), 2);
    assert_eq!(with_there.to_plain_text(), "Hi there  and !");
    assert_eq!(removed.to_plain_text(), "Hi !");
}

#[test]
fn append_merges_compatible_boundary_spans_and_shifts_placeholders() {
    let m = Placeholder::new(Mention { handle: "@rust" });

    let left = AttributedText::builder()
        .push_attributed("Super", [bold()])
        .unwrap()
        .build();
    let right = AttributedText::builder()
        .push_attributed(" Editor ", [bold()])
        .unwrap()
        .push_placeholder(m.clone(), [italics()])
        .unwrap()
        .build();

    let combined = left.append(&right);
    assert_eq!(combined.to_plain_text(), "Super Editor ");
    assert_eq!(
        combined.spans().spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..13)]
    );
    assert_eq!(combined.placeholder_at(13), Some(&m));
    assert_eq!(
        combined.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 13..16)]
    );

    // Operands are untouched.
    assert_eq!(left.to_plain_text(), "Super");
    assert!(!left.has_placeholders());
    assert_eq!(right.to_plain_text(), " Editor ");
}

#[test]
fn attribution_edits_preserve_original_and_share_text_and_placeholders() {
    let mention = Placeholder::new(Mention { handle: "@matt" });
    let original = AttributedText::builder()
        .push_attributed("Hello ", [bold()])
        .unwrap()
        .push_placeholder(mention.clone(), [italics()])
        .unwrap()
        .push_str(" world")
        .build();

    let with_link = original
        .add_attribution(link("https://a.example"), 0..5)
        .unwrap();
    let overwritten = with_link
        .add_attribution_with_options(
            link("https://b.example"),
            0..5,
            AddAttributionOptions::overwrite(),
        )
        .unwrap();
    let toggled = overwritten.toggle_attribution(bold(), 0..6).unwrap();
    let removed_one = overwritten.remove_attribution(&italics(), 6..9).unwrap();
    let removed_by_id = overwritten.remove_attributions_by_id("link", 0..5).unwrap();
    let removed_matching = overwritten
        .remove_attributions_matching(0..overwritten.byte_len(), |a| a.id() == "bold")
        .unwrap();
    let cleared_range = overwritten.clear_attributions(0..6).unwrap();
    let cleared_all = overwritten.clear_all_attributions();

    // Every attribution-only transformation shares the backing text and placeholders.
    for derived in [
        &with_link,
        &overwritten,
        &toggled,
        &removed_one,
        &removed_by_id,
        &removed_matching,
        &cleared_range,
        &cleared_all,
    ] {
        assert!(std::ptr::eq(
            original.as_str_with_placeholders(),
            derived.as_str_with_placeholders()
        ));
        assert!(std::ptr::eq(
            original.placeholders(),
            derived.placeholders()
        ));
    }

    // Verify semantics of each derived value.
    assert_eq!(
        with_link.spans().spans_for_id("link"),
        &[AttributionSpan::new(link("https://a.example"), 0..5)]
    );
    assert_eq!(
        overwritten.spans().spans_for_id("link"),
        &[AttributionSpan::new(link("https://b.example"), 0..5)]
    );
    assert_eq!(toggled.spans().spans_for_id("bold"), []);
    assert_eq!(removed_one.spans().spans_for_id("italics"), []);
    assert_eq!(removed_by_id.spans().spans_for_id("link"), []);
    assert_eq!(removed_matching.spans().spans_for_id("bold"), []);
    assert_eq!(cleared_range.spans().spans_for_id("bold"), []);
    assert_eq!(cleared_range.spans().spans_for_id("link"), []);
    assert_eq!(
        cleared_range.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 6..9)]
    );
    assert!(cleared_all.spans().is_empty());

    // Original is completely unchanged.
    assert_eq!(
        original.spans().spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..6)]
    );
    assert_eq!(
        original.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 6..9)]
    );
    assert_eq!(original.spans().spans_for_id("link"), []);
    assert_eq!(original.placeholder_at(6), Some(&mention));
}

#[test]
fn replace_attributions_validates_and_shares_backing_storage() {
    let mention = Placeholder::new(Mention { handle: "@rust" });
    let base = AttributedText::builder()
        .push_str("🦀 ")
        .push_placeholder(mention.clone(), [bold()])
        .unwrap()
        .build();

    // Replacing with equal spans short-circuits cleanly and shares backing storage.
    let same = base.replace_attributions(base.spans().clone()).unwrap();
    assert_eq!(same, base);
    assert!(std::ptr::eq(
        base.as_str_with_placeholders(),
        same.as_str_with_placeholders()
    ));
    assert!(std::ptr::eq(base.placeholders(), same.placeholders()));

    // Replacing with valid new spans preserves text & placeholders by sharing.
    let new_spans = AttributedSpans::new()
        .add_attribution(italics(), 0..base.byte_len())
        .unwrap();
    let replaced = base.replace_attributions(new_spans).unwrap();
    assert!(std::ptr::eq(
        base.as_str_with_placeholders(),
        replaced.as_str_with_placeholders()
    ));
    assert!(std::ptr::eq(base.placeholders(), replaced.placeholders()));
    assert_eq!(replaced.spans().spans_for_id("bold"), []);
    assert_eq!(
        replaced.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 0..base.byte_len())]
    );
    assert_eq!(replaced.placeholder_at(5), Some(&mention));

    // Invalid UTF-8 boundary (middle of 4-byte emoji) is rejected.
    let bad_utf8 = AttributedSpans::new()
        .add_attribution(italics(), 0..2)
        .unwrap();
    assert_eq!(
        base.replace_attributions(bad_utf8),
        Err(AttributedTextError::InvalidUtf8Boundary { offset: 2 })
    );

    // Out-of-bounds span is rejected.
    let bad_bounds = AttributedSpans::new()
        .add_attribution(italics(), 0..(base.byte_len() + 1))
        .unwrap();
    assert_eq!(
        base.replace_attributions(bad_bounds),
        Err(AttributedTextError::InvalidRange {
            range: 0..(base.byte_len() + 1),
            len: Some(base.byte_len())
        })
    );
}

#[test]
fn noop_structural_edits_share_backing_storage() {
    let mention = Placeholder::new(Mention { handle: "@matt" });
    let original = AttributedText::builder()
        .push_attributed("Hello ", [bold()])
        .unwrap()
        .push_placeholder(mention, [italics()])
        .unwrap()
        .build();

    let appended_empty = original.append(&AttributedText::empty());
    let appended_empty_str = original.append_str("");
    let inserted_empty = original.insert(0, &AttributedText::empty()).unwrap();
    let inserted_empty_str = original.insert_str(0, "", &[]).unwrap();
    let removed_empty = original.remove_range(3..3).unwrap();
    let replaced_empty = original
        .replace_range(3..3, &AttributedText::empty())
        .unwrap();
    let copied_full = original.copy_range(0..original.byte_len()).unwrap();

    for same in [
        &appended_empty,
        &appended_empty_str,
        &inserted_empty,
        &inserted_empty_str,
        &removed_empty,
        &replaced_empty,
        &copied_full,
    ] {
        assert_eq!(same, &original);
        assert!(std::ptr::eq(
            original.as_str_with_placeholders(),
            same.as_str_with_placeholders()
        ));
        assert!(std::ptr::eq(original.placeholders(), same.placeholders()));
    }
}

#[test]
fn append_and_insert_placeholder_leave_original_unchanged() {
    let m1 = Placeholder::new(Mention { handle: "@alice" });
    let m2 = Placeholder::new(Mention { handle: "@bob" });

    let base = AttributedText::new("Hi!");
    let with_appended = base.append_placeholder(m1.clone());
    let with_inserted = with_appended
        .insert_placeholder(2, m2.clone(), &[italics()])
        .unwrap();

    assert_eq!(base.to_plain_text(), "Hi!");
    assert!(!base.has_placeholders());

    assert_eq!(with_appended.placeholder_at(3), Some(&m1));
    assert_eq!(with_appended.placeholders().len(), 1);
    assert!(with_appended.spans().is_empty());

    assert_eq!(with_inserted.placeholder_at(2), Some(&m2));
    assert_eq!(
        with_inserted.placeholder_at(3 + PLACEHOLDER_UTF8_LEN),
        Some(&m1)
    );
    assert_eq!(
        with_inserted.spans().spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 2..5)]
    );
}
