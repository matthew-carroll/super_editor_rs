//! Integration tests for [`AttributedSpans`], conflict/merge resolution,
//! collapsing, markers/events, and structural span operations.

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

#[test]
fn add_merges_overlapping_and_adjacent_compatible_spans() {
    let mut spans = AttributedSpans::new();
    assert!(spans.is_empty());

    spans.add_attribution(bold(), 0..4).unwrap();
    spans.add_attribution(bold(), 4..8).unwrap(); // touches right
    spans.add_attribution(bold(), 6..10).unwrap(); // overlaps
    spans.add_attribution(bold(), 12..15).unwrap(); // separate
    spans.add_attribution(bold(), 10..12).unwrap(); // bridges gap

    assert_eq!(
        spans.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..15)]
    );
    assert_eq!(spans.span_count(), 1);
}

#[test]
fn add_with_auto_merge_false_keeps_adjacent_spans_distinct() {
    let mut spans = AttributedSpans::new();
    let opts = AddAttributionOptions::new().with_auto_merge(false);

    spans
        .add_attribution_with_options(bold(), 0..4, opts)
        .unwrap();
    spans
        .add_attribution_with_options(bold(), 4..8, opts)
        .unwrap();
    spans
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
    spans
        .add_attribution_with_options(bold(), 2..6, opts)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..8),
            AttributionSpan::new(bold(), 8..12)
        ]
    );
}

#[test]
fn conflicting_same_id_fails_atomically_by_default() {
    let mut spans = AttributedSpans::new();
    spans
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
    // Atomicity: original spans remain untouched.
    assert_eq!(spans, snapshot);

    // Touching (non-overlapping) conflicting spans are allowed.
    spans
        .add_attribution(link("https://b.example"), 8..12)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[
            AttributionSpan::new(link("https://a.example"), 2..8),
            AttributionSpan::new(link("https://b.example"), 8..12),
        ]
    );
}

#[test]
fn overwrite_conflicting_splits_clips_and_coalesces_flanking_spans() {
    let mut spans = AttributedSpans::new();
    let overwrite = AddAttributionOptions::overwrite();

    // Split in the middle: [0..10 A] + overwrite [3..7 B] => [0..3 A, 3..7 B, 7..10 A]
    spans.add_attribution(link("A"), 0..10).unwrap();
    spans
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
    spans
        .add_attribution_with_options(link("A"), 3..7, overwrite)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[AttributionSpan::new(link("A"), 0..10)]
    );

    // Partial left/right overwrite across a boundary:
    // [0..5 A, 5..10 B] + overwrite [2..7 A] => [0..7 A, 7..10 B]
    spans.clear_all();
    spans.add_attribution(link("A"), 0..5).unwrap();
    spans.add_attribution(link("B"), 5..10).unwrap();
    spans
        .add_attribution_with_options(link("A"), 2..7, overwrite)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[
            AttributionSpan::new(link("A"), 0..7),
            AttributionSpan::new(link("B"), 7..10)
        ]
    );

    // Reverse side: [0..5 B, 5..10 A] + overwrite [3..8 A] => [0..3 B, 3..10 A]
    spans.clear_all();
    spans.add_attribution(link("B"), 0..5).unwrap();
    spans.add_attribution(link("A"), 5..10).unwrap();
    spans
        .add_attribution_with_options(link("A"), 3..8, overwrite)
        .unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[
            AttributionSpan::new(link("B"), 0..3),
            AttributionSpan::new(link("A"), 3..10)
        ]
    );
}

#[test]
fn non_mergeable_attribution_never_merges_and_conflicts_on_overlap() {
    let mut spans = AttributedSpans::new();
    let tok = Attribution::new(NonMergeableToken("x"));

    spans.add_attribution(tok.clone(), 0..3).unwrap();
    spans.add_attribution(tok.clone(), 3..6).unwrap();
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
    let mut spans = AttributedSpans::new();
    spans.add_attribution(bold(), 0..10).unwrap();
    spans.add_attribution(italics(), 2..8).unwrap();
    spans.add_attribution(link("A"), 0..5).unwrap();
    spans.add_attribution(link("B"), 5..10).unwrap();

    // Remove bold in middle splits [0..10] -> [0..3, 7..10].
    spans.remove_attribution(&bold(), 3..7).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..3),
            AttributionSpan::new(bold(), 7..10)
        ]
    );

    // Removing link("A") over 0..10 leaves link("B") untouched.
    spans.remove_attribution(&link("A"), 0..10).unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[AttributionSpan::new(link("B"), 5..10)]
    );

    // Removing by ID removes link("B") regardless of payload.
    spans.remove_attributions_by_id("link", 6..9).unwrap();
    assert_eq!(
        spans.spans_for_id("link"),
        &[
            AttributionSpan::new(link("B"), 5..6),
            AttributionSpan::new(link("B"), 9..10)
        ]
    );

    // Toggle bold on 0..10: not fully covered -> fills entire 0..10.
    spans.toggle_attribution(bold(), 0..10).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..10)]
    );

    // Toggle bold on 2..6: fully covered -> removes 2..6.
    spans.toggle_attribution(bold(), 2..6).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..2),
            AttributionSpan::new(bold(), 6..10)
        ]
    );

    // Clear all attributions in 0..10 removes every ID bucket.
    spans.clear_attributions(0..10).unwrap();
    assert!(spans.is_empty());
    assert_eq!(spans.span_count(), 0);
}

#[test]
fn empty_and_inverted_range_edge_cases() {
    let mut spans = AttributedSpans::new();
    // Empty ranges are no-ops.
    spans.add_attribution(bold(), 3..3).unwrap();
    spans.remove_attribution(&bold(), 3..3).unwrap();
    spans.toggle_attribution(bold(), 3..3).unwrap();
    spans.clear_attributions(3..3).unwrap();
    spans.contract_range(3..3).unwrap();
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
    let mut spans = AttributedSpans::from_spans([
        AttributionSpan::new(bold(), 2..8),
        AttributionSpan::new(italics(), 5..10),
    ])
    .unwrap();
    spans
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
    let mut spans = AttributedSpans::from_spans([
        AttributionSpan::new(bold(), 2..8),
        AttributionSpan::new(italics(), 5..10),
    ])
    .unwrap();
    spans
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
    let mut spans = AttributedSpans::new();
    spans.add_attribution(bold(), 0..4).unwrap();
    spans.add_attribution(bold(), 8..12).unwrap();
    spans.add_attribution(italics(), 2..10).unwrap();

    // Contracting 4..8 removes gap between the two bold spans -> they coalesce!
    spans.contract_range(4..8).unwrap();
    assert_eq!(
        spans.spans_for_id("bold"),
        &[AttributionSpan::new(bold(), 0..8)]
    );
    assert_eq!(
        spans.spans_for_id("italics"),
        &[AttributionSpan::new(italics(), 2..6)]
    );

    // push_back_from splits spans crossing offset and shifts trailing spans.
    spans.push_back_from(4, 3);
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..4),
            AttributionSpan::new(bold(), 7..11)
        ]
    );
    assert_eq!(
        spans.spans_for_id("italics"),
        &[
            AttributionSpan::new(italics(), 2..4),
            AttributionSpan::new(italics(), 7..9)
        ]
    );

    // expand_at stretches spans strictly crossing offset and shifts spans starting >= offset.
    spans.expand_at(3, 2);
    assert_eq!(
        spans.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..6),
            AttributionSpan::new(bold(), 9..13)
        ]
    );
    assert_eq!(
        spans.spans_for_id("italics"),
        &[
            AttributionSpan::new(italics(), 2..6),
            AttributionSpan::new(italics(), 9..11)
        ]
    );

    // copy_region clips and rebases to 0..range.len().
    let region = spans.copy_region(3..10).unwrap();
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
    let mut unmerged = AttributedSpans::new();
    let no_merge = AddAttributionOptions::new().with_auto_merge(false);
    unmerged
        .add_attribution_with_options(bold(), 0..3, no_merge)
        .unwrap();
    unmerged
        .add_attribution_with_options(bold(), 3..6, no_merge)
        .unwrap();
    unmerged.contract_range(8..10).unwrap();
    assert_eq!(
        unmerged.spans_for_id("bold"),
        &[
            AttributionSpan::new(bold(), 0..3),
            AttributionSpan::new(bold(), 3..6)
        ]
    );
}
