//! Integration tests for [`AttributedSpans`], conflict/merge resolution,
//! collapsing, markers/events, and structural span operations.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use attributed_text::{
    AddAttributionOptions, AttributedSpans, AttributedTextError, Attribution, AttributionData,
    AttributionEvent, AttributionSpan, MultiAttributionSpan, SpanMarker, SpanMarkerType,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Link {
    url: &'static str,
}

impl AttributionData for Link {
    fn id(&self) -> &'static str {
        "link"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct NonMergeableToken(&'static str);

impl AttributionData for NonMergeableToken {
    fn id(&self) -> &'static str {
        "token"
    }

    fn can_merge_with(&self, _other: &Attribution) -> bool {
        false
    }
}

fn bold() -> Attribution {
    Attribution::named("bold")
}

fn italics() -> Attribution {
    Attribution::named("italics")
}

fn link(url: &'static str) -> Attribution {
    Attribution::new(Link { url })
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn add_merges_overlapping_and_adjacent_compatible_spans() {
    let empty = AttributedSpans::new();
    assert!(empty.is_empty());

    let spans = empty
        .add_attribution(bold(), 0..4)
        .unwrap()
        .add_attribution(bold(), 4..8) // touches right
        .unwrap()
        .add_attribution(bold(), 6..10) // overlaps
        .unwrap()
        .add_attribution(bold(), 12..15) // separate
        .unwrap()
        .add_attribution(bold(), 10..12) // bridges gap
        .unwrap();

    assert!(empty.is_empty());
    assert_eq!(
        spans.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..15)]
    );
    assert_eq!(spans.span_count(), 1);
}

#[test]
fn add_with_auto_merge_false_keeps_adjacent_spans_distinct() {
    let opts = AddAttributionOptions::new().with_auto_merge(false);

    let spans = AttributedSpans::new()
        .add_attribution_with_options(bold(), 0..4, opts)
        .unwrap()
        .add_attribution_with_options(bold(), 4..8, opts)
        .unwrap()
        .add_attribution_with_options(bold(), 8..12, opts)
        .unwrap();

    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..4),
            AttributionSpan::new(bold(), 4..8),
            AttributionSpan::new(bold(), 8..12),
        ]
    );

    // Every byte in 0..12 is still covered by `bold` even though spans are unmerged.
    assert!(spans.has_attributions_within(0..12, &[bold()]));
    assert_eq!(spans.attributions_throughout(0..12), vec![bold()]);

    // Overlapping compatible range merges the spans it overlaps without disturbing untouched seams.
    let merged = spans
        .add_attribution_with_options(bold(), 2..6, opts)
        .unwrap();
    assert_eq!(
        merged.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..8),
            AttributionSpan::new(bold(), 8..12)
        ]
    );
    // Original stays untouched.
    assert_eq!(spans.spans_for_id("bold").len(), 3);
}

#[test]
fn conflicting_same_id_fails_atomically_by_default() {
    let spans = AttributedSpans::new()
        .add_attribution(link("https://a.example"), 2..8)
        .unwrap();
    let snapshot = spans.clone();

    let err = spans
        .add_attribution(link("https://b.example"), 5..12)
        .unwrap_err();
    assert_eq!(
        err,
        AttributedTextError::ConflictingAttribution {
            existing: link("https://a.example"),
            new: link("https://b.example"),
            conflict_range: 5..8,
        }
    );
    // Original spans remain untouched.
    assert_eq!(spans, snapshot);

    // Touching (non-overlapping) conflicting spans are allowed.
    let updated = spans
        .add_attribution(link("https://b.example"), 8..12)
        .unwrap();
    assert_eq!(
        updated.spans_for_id("link"),
        &[
            AttributionSpan::new(link("https://a.example"), 2..8),
            AttributionSpan::new(link("https://b.example"), 8..12),
        ]
    );
}

#[test]
fn overwrite_conflicting_splits_clips_and_coalesces_flanking_spans() {
    let overwrite = AddAttributionOptions::overwrite();

    // Split in the middle: [0..10 A] + overwrite [3..7 B] => [0..3 A, 3..7 B, 7..10 A]
    let spans = AttributedSpans::new()
        .add_attribution(link("A"), 0..10)
        .unwrap()
        .add_attribution_with_options(link("B"), 3..7, overwrite)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[
            AttributionSpan::new(link("A"), 0..3),
            AttributionSpan::new(link("B"), 3..7),
            AttributionSpan::new(link("A"), 7..10),
        ]
    );

    // Overwriting [3..7] back with A merges with both flanking A spans into [0..10 A].
    let restored = spans
        .add_attribution_with_options(link("A"), 3..7, overwrite)
        .unwrap();
    assert_eq!(
        restored.spans_for_id("link"),
        &[AttributionSpan::new(link("A"), 0..10)]
    );

    // Partial left/right overwrite across a boundary:
    // [0..5 A, 5..10 B] + overwrite [2..7 A] => [0..7 A, 7..10 B]
    let left_partial = AttributedSpans::new()
        .add_attribution(link("A"), 0..5)
        .unwrap()
        .add_attribution(link("B"), 5..10)
        .unwrap()
        .add_attribution_with_options(link("A"), 2..7, overwrite)
        .unwrap();
    assert_eq!(
        left_partial.spans_for_id("link"),
        &[
            AttributionSpan::new(link("A"), 0..7),
            AttributionSpan::new(link("B"), 7..10)
        ]
    );

    // Reverse side: [0..5 B, 5..10 A] + overwrite [3..8 A] => [0..3 B, 3..10 A]
    let right_partial = AttributedSpans::new()
        .add_attribution(link("B"), 0..5)
        .unwrap()
        .add_attribution(link("A"), 5..10)
        .unwrap()
        .add_attribution_with_options(link("A"), 3..8, overwrite)
        .unwrap();
    assert_eq!(
        right_partial.spans_for_id("link"),
        &[
            AttributionSpan::new(link("B"), 0..3),
            AttributionSpan::new(link("A"), 3..10)
        ]
    );
}

#[test]
fn non_mergeable_attribution_never_merges_and_conflicts_on_overlap() {
    let tok = Attribution::new(NonMergeableToken("x"));

    let spans = AttributedSpans::new()
        .add_attribution(tok.clone(), 0..3)
        .unwrap()
        .add_attribution(tok.clone(), 3..6)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("token"),
        &[
            AttributionSpan::new(tok.clone(), 0..3),
            AttributionSpan::new(tok.clone(), 3..6)
        ]
    );

    let err = spans.add_attribution(tok, 2..4).unwrap_err();
    assert!(
        matches!(err, AttributedTextError::ConflictingAttribution { conflict_range, .. } if conflict_range == (2..3))
    );
}

#[test]
fn remove_clear_and_toggle_operations() {
    let spans = AttributedSpans::new()
        .add_attribution(bold(), 0..10)
        .unwrap()
        .add_attribution(italics(), 2..8)
        .unwrap()
        .add_attribution(link("A"), 0..5)
        .unwrap()
        .add_attribution(link("B"), 5..10)
        .unwrap();

    // Remove bold in middle splits [0..10] -> [0..3, 7..10].
    let spans = spans.remove_attribution(&bold(), 3..7).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..3),
            AttributionSpan::new(bold(), 7..10)
        ]
    );

    // Removing link("A") over 0..10 leaves link("B") untouched.
    let spans = spans.remove_attribution(&link("A"), 0..10).unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[AttributionSpan::new(link("B"), 5..10)]
    );

    // Removing by ID removes link("B") regardless of payload.
    let spans = spans.remove_attributions_by_id("link", 6..9).unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[
            AttributionSpan::new(link("B"), 5..6),
            AttributionSpan::new(link("B"), 9..10)
        ]
    );

    // Toggle bold on 0..10: not fully covered -> fills entire 0..10.
    let spans = spans.toggle_attribution(bold(), 0..10).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..10)]
    );

    // Toggle bold on 2..6: fully covered -> removes 2..6.
    let spans = spans.toggle_attribution(bold(), 2..6).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..2),
            AttributionSpan::new(bold(), 6..10)
        ]
    );

    // Clear all attributions in 0..10 removes every ID bucket.
    let cleared = spans.clear_attributions(0..10).unwrap();
    assert!(cleared.is_empty());
    assert_eq!(cleared.span_count(), 0);
}

#[test]
fn empty_and_inverted_range_edge_cases() {
    let spans = AttributedSpans::new();
    // Empty ranges are no-ops.
    assert_eq!(spans.add_attribution(bold(), 3..3).unwrap(), spans);
    assert_eq!(spans.remove_attribution(&bold(), 3..3).unwrap(), spans);
    assert_eq!(spans.toggle_attribution(bold(), 3..3).unwrap(), spans);
    assert_eq!(spans.clear_attributions(3..3).unwrap(), spans);
    assert_eq!(spans.contract_range(3..3).unwrap(), spans);
    assert!(spans.is_empty());
    assert!(spans.has_attributions_within(3..3, &[]));
    assert!(!spans.has_attributions_within(3..3, &[bold()]));
    assert_eq!(spans.attributions_throughout(3..3), Vec::new());
    assert_eq!(spans.attributions_in_range(3..3), Vec::new());

    // Inverted ranges return InvalidRange { len: None }.
    let inverted = std::ops::Range { start: 5, end: 2 };
    assert_eq!(
        spans.add_attribution(bold(), inverted.clone()),
        Err(AttributedTextError::InvalidRange {
            range: inverted.clone(),
            len: None,
        })
    );
    assert_eq!(
        spans.remove_attribution(&bold(), inverted.clone()),
        Err(AttributedTextError::InvalidRange {
            range: inverted.clone(),
            len: None,
        })
    );
    assert_eq!(
        spans.contract_range(inverted.clone()),
        Err(AttributedTextError::InvalidRange {
            range: inverted.clone(),
            len: None,
        })
    );
    assert_eq!(
        spans.copy_region(inverted.clone()),
        Err(AttributedTextError::InvalidRange {
            range: inverted,
            len: None,
        })
    );
}

#[test]
fn span_queries_and_constraining() {
    let spans = AttributedSpans::from_spans([
        AttributionSpan::new(bold(), 2..8),
        AttributionSpan::new(italics(), 5..10),
    ])
    .unwrap()
    .add_attribution(link("https://example.com"), 8..12)
    .unwrap();

    assert!(!spans.has_attribution_at(1, &bold()));
    assert!(spans.has_attribution_at(2, &bold()));
    assert!(spans.has_attribution_at(7, &bold()));
    assert!(!spans.has_attribution_at(8, &bold())); // half-open!

    assert_eq!(spans.attributions_at(6), vec![bold(), italics()]);
    assert_eq!(
        spans.attributions_in_range(4..9),
        vec![bold(), italics(), link("https://example.com")]
    );
    assert_eq!(spans.attributions_throughout(5..8), vec![bold(), italics()]);
    assert_eq!(
        spans.span_at(6, &bold()),
        Some(&AttributionSpan::new(bold(), 2..8))
    );
    assert_eq!(
        AttributionSpan::new(bold(), 2..8).constrain(4..12),
        Some(AttributionSpan::new(bold(), 4..8))
    );
    assert_eq!(AttributionSpan::new(bold(), 2..8).constrain(8..12), None);
}

#[test]
fn markers_events_and_collapse_spans() {
    let spans = AttributedSpans::from_spans([
        AttributionSpan::new(bold(), 2..8),
        AttributionSpan::new(italics(), 5..10),
    ])
    .unwrap()
    .add_attribution(link("https://example.com"), 8..12)
    .unwrap();

    // Markers at offset 8 must put bold's End before link's Start.
    let markers = spans.markers();
    assert_eq!(
        markers,
        vec![
            SpanMarker {
                attribution: bold(),
                offset: 2,
                marker_type: SpanMarkerType::Start,
            },
            SpanMarker {
                attribution: italics(),
                offset: 5,
                marker_type: SpanMarkerType::Start,
            },
            SpanMarker {
                attribution: bold(),
                offset: 8,
                marker_type: SpanMarkerType::End,
            },
            SpanMarker {
                attribution: link("https://example.com"),
                offset: 8,
                marker_type: SpanMarkerType::Start,
            },
            SpanMarker {
                attribution: italics(),
                offset: 10,
                marker_type: SpanMarkerType::End,
            },
            SpanMarker {
                attribution: link("https://example.com"),
                offset: 12,
                marker_type: SpanMarkerType::End,
            },
        ]
    );

    // Events group endings & startings per offset.
    assert_eq!(
        spans.attribution_events(),
        vec![
            AttributionEvent {
                offset: 2,
                ending: vec![],
                starting: vec![bold()],
            },
            AttributionEvent {
                offset: 5,
                ending: vec![],
                starting: vec![italics()],
            },
            AttributionEvent {
                offset: 8,
                ending: vec![bold()],
                starting: vec![link("https://example.com")],
            },
            AttributionEvent {
                offset: 10,
                ending: vec![italics()],
                starting: vec![],
            },
            AttributionEvent {
                offset: 12,
                ending: vec![link("https://example.com")],
                starting: vec![],
            },
        ]
    );

    // Collapse into contiguous runs partitioning 0..14.
    let collapsed = spans.collapse_spans(14);
    assert_eq!(
        collapsed,
        vec![
            MultiAttributionSpan::new(vec![], 0..2),
            MultiAttributionSpan::new(vec![bold()], 2..5),
            MultiAttributionSpan::new(vec![bold(), italics()], 5..8),
            MultiAttributionSpan::new(vec![italics(), link("https://example.com")], 8..10),
            MultiAttributionSpan::new(vec![link("https://example.com")], 10..12),
            MultiAttributionSpan::new(vec![], 12..14),
        ]
    );
    assert!(collapsed[2].contains(&bold()));
    assert!(collapsed[2].has_id("italics"));
    assert_eq!(spans.collapse_spans(0), Vec::new());

    // Clamps spans extending beyond content_len.
    let clamped = spans.collapse_spans(9);
    assert_eq!(
        clamped.last(),
        Some(&MultiAttributionSpan::new(
            vec![italics(), link("https://example.com")],
            8..9,
        ))
    );
}

#[test]
fn structural_span_operations_push_expand_contract_and_copy() {
    let base = AttributedSpans::new()
        .add_attribution(bold(), 0..4)
        .unwrap()
        .add_attribution(bold(), 8..12)
        .unwrap()
        .add_attribution(italics(), 2..10)
        .unwrap();

    // Contracting 4..8 removes gap between the two bold spans -> they coalesce!
    let contracted = base.contract_range(4..8).unwrap();
    assert_eq!(
        contracted.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..8)]
    );
    assert_eq!(
        contracted.spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 2..6)]
    );
    // Original `base` is unaffected.
    assert_eq!(
        base.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..4),
            AttributionSpan::new(bold(), 8..12)
        ]
    );

    // push_back_from splits spans crossing offset and shifts trailing spans.
    let split = contracted.push_back_from(4, 3);
    assert_eq!(
        split.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..4),
            AttributionSpan::new(bold(), 7..11)
        ]
    );
    assert_eq!(
        split.spans_for_id("italics"),
        &[
            AttributionSpan::new(italics(), 2..4),
            AttributionSpan::new(italics(), 7..9)
        ]
    );

    // expand_at stretches spans strictly crossing offset and shifts spans starting >= offset.
    let expanded = split.expand_at(3, 2);
    assert_eq!(
        expanded.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..6),
            AttributionSpan::new(bold(), 9..13)
        ]
    );
    assert_eq!(
        expanded.spans_for_id("italics"),
        &[
            AttributionSpan::new(italics(), 2..6),
            AttributionSpan::new(italics(), 9..11)
        ]
    );

    // copy_region clips and rebases to 0..range.len().
    let region = expanded.copy_region(3..10).unwrap();
    assert_eq!(
        region.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..3),
            AttributionSpan::new(bold(), 6..7)
        ]
    );
    assert_eq!(
        region.spans_for_id("italics"),
        &[
            AttributionSpan::new(italics(), 0..3),
            AttributionSpan::new(italics(), 6..7)
        ]
    );

    // Unmerged adjacent spans outside a contraction stay unmerged.
    let no_merge = AddAttributionOptions::new().with_auto_merge(false);
    let unmerged = AttributedSpans::new()
        .add_attribution_with_options(bold(), 0..3, no_merge)
        .unwrap()
        .add_attribution_with_options(bold(), 3..6, no_merge)
        .unwrap()
        .contract_range(8..10)
        .unwrap();
    assert_eq!(
        unmerged.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..3),
            AttributionSpan::new(bold(), 3..6)
        ]
    );
}

#[test]
fn transformations_do_not_mutate_original_and_share_untouched_buckets() {
    let original = AttributedSpans::new()
        .add_attribution(bold(), 0..6)
        .unwrap()
        .add_attribution(italics(), 2..8)
        .unwrap();

    let added = original.add_attribution(link("A"), 0..4).unwrap();
    let removed = original.remove_attribution(&bold(), 0..3).unwrap();
    let removed_by_id = original.remove_attributions_by_id("bold", 0..6).unwrap();
    let removed_matching = original
        .remove_attributions_matching(0..8, |a| a.id() == "italics")
        .unwrap();
    let toggled = original.toggle_attribution(bold(), 0..6).unwrap();
    let cleared = original.clear_attributions(0..8).unwrap();
    let pushed = original.push_back(4);
    let gapped = original.push_back_from(3, 2);
    let expanded = original.expand_at(3, 2);
    let contracted = original.contract_range(2..4).unwrap();

    // Original remains completely unchanged after every transformation.
    assert_eq!(
        original.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..6)]
    );
    assert_eq!(
        original.spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 2..8)]
    );
    assert_eq!(original.spans_for_id("link"), &[]);

    // Untouched attribution buckets share backing storage via Arc.
    assert!(std::ptr::eq(
        original.spans_for_id("bold").as_ptr(),
        added.spans_for_id("bold").as_ptr(),
    ));
    assert!(std::ptr::eq(
        original.spans_for_id("italics").as_ptr(),
        removed.spans_for_id("italics").as_ptr(),
    ));
    assert!(std::ptr::eq(
        original.spans_for_id("italics").as_ptr(),
        removed_by_id.spans_for_id("italics").as_ptr(),
    ));
    assert!(std::ptr::eq(
        original.spans_for_id("bold").as_ptr(),
        removed_matching.spans_for_id("bold").as_ptr(),
    ));

    // Verify expected outcomes of each derived value.
    assert_eq!(toggled.spans_for_id("bold"), &[]);
    assert!(cleared.is_empty());
    assert_eq!(
        pushed.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 4..10)]
    );
    assert_eq!(
        gapped.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..3),
            AttributionSpan::new(bold(), 5..8)
        ]
    );
    assert_eq!(
        expanded.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..8)]
    );
    assert_eq!(
        contracted.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..4)]
    );
}

#[test]
fn equal_spans_and_multi_attribution_spans_have_equal_hashes() {
    let a = AttributedSpans::new()
        .add_attribution(bold(), 0..5)
        .unwrap()
        .add_attribution(italics(), 2..7)
        .unwrap();
    let b = AttributedSpans::from_spans([
        AttributionSpan::new(italics(), 2..7),
        AttributionSpan::new(bold(), 0..5),
    ])
    .unwrap();

    assert_eq!(a, b);
    assert_eq!(hash_of(&a), hash_of(&b));

    let collapsed_a = a.collapse_spans(7);
    let collapsed_b = b.collapse_spans(7);
    assert_eq!(collapsed_a, collapsed_b);
    assert_eq!(hash_of(&collapsed_a), hash_of(&collapsed_b));
}
