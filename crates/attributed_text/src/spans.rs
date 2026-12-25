//! Attribution span storage, queries, collapsing, and structural edits.
//!
//! [`AttributedSpans`] is an immutable, cheaply cloneable collection tracking
//! all [`Attribution`] ranges applied to a sequence of UTF-8 byte offsets using
//! half-open `[start, end)` ranges (`Range<usize>`).
//!
//! Internally, spans are grouped by [`Attribution::id`] in sorted,
//! non-overlapping, reference-counted slices. Transformation methods leave
//! `self` unchanged and return a new [`AttributedSpans`], structurally sharing
//! untouched attribution buckets across revisions. This representation
//! guarantees by construction that spans are always balanced, allows
//! $O(\log n)$ lookups within each ID, and makes conflict detection,
//! collapsing, and range edits straightforward.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use crate::{AttributedTextError, Attribution};

/// Options controlling how [`AttributedSpans::add_attribution_with_options`]
/// resolves adjacent and overlapping spans of the same attribution ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AddAttributionOptions {
    /// When `true` (the default), touching spans whose attributions can merge
    /// via [`Attribution::can_merge_with`] coalesce into a single contiguous span.
    ///
    /// When `false`, adjacent compatible spans remain distinct. Note that
    /// *overlapping* compatible spans always merge because two spans with the
    /// same ID cannot overlap.
    pub auto_merge: bool,
    /// When `true`, any existing incompatible span with the same ID that
    /// overlaps the target range is clipped or split to make room for the new
    /// attribution instead of returning
    /// [`AttributedTextError::ConflictingAttribution`].
    ///
    /// Defaults to `false`.
    pub overwrite_conflicting: bool,
}

impl AddAttributionOptions {
    /// Creates default options (`auto_merge: true`, `overwrite_conflicting: false`).
    pub const fn new() -> Self {
        Self {
            auto_merge: true,
            overwrite_conflicting: false,
        }
    }

    /// Creates options that overwrite conflicting spans (`auto_merge: true`,
    /// `overwrite_conflicting: true`).
    pub const fn overwrite() -> Self {
        Self {
            auto_merge: true,
            overwrite_conflicting: true,
        }
    }

    /// Sets [`Self::auto_merge`] and returns the updated options.
    #[must_use]
    pub const fn with_auto_merge(mut self, auto_merge: bool) -> Self {
        self.auto_merge = auto_merge;
        self
    }

    /// Sets [`Self::overwrite_conflicting`] and returns the updated options.
    #[must_use]
    pub const fn with_overwrite_conflicting(mut self, overwrite_conflicting: bool) -> Self {
        self.overwrite_conflicting = overwrite_conflicting;
        self
    }
}

impl Default for AddAttributionOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// A single [`Attribution`] applied over a half-open byte range (`start..end`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AttributionSpan {
    /// The semantic attribution applied over [`Self::range`].
    pub attribution: Attribution,
    /// Half-open UTF-8 byte range (`start..end`).
    pub range: Range<usize>,
}

impl AttributionSpan {
    /// Creates a new [`AttributionSpan`].
    pub const fn new(attribution: Attribution, range: Range<usize>) -> Self {
        Self { attribution, range }
    }

    /// Returns the byte length of this span.
    pub const fn len(&self) -> usize {
        self.range.end.saturating_sub(self.range.start)
    }

    /// Returns `true` if this span covers zero bytes.
    pub const fn is_empty(&self) -> bool {
        self.range.start >= self.range.end
    }

    /// Intersects this span with `bounds`, returning `None` if the intersection
    /// is empty.
    pub fn constrain(&self, bounds: Range<usize>) -> Option<Self> {
        let start = self.range.start.max(bounds.start);
        let end = self.range.end.min(bounds.end);
        (start < end).then(|| Self::new(self.attribution.clone(), start..end))
    }
}

/// A contiguous half-open byte range with the complete set of attributions
/// active throughout that range.
///
/// Produced by [`AttributedSpans::collapse_spans`] and
/// [`crate::AttributedText::collapse_spans`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MultiAttributionSpan {
    /// Active attributions over [`Self::range`], ordered deterministically by
    /// [`Attribution::id`].
    pub attributions: Vec<Attribution>,
    /// Half-open UTF-8 byte range (`start..end`).
    pub range: Range<usize>,
}

impl MultiAttributionSpan {
    /// Creates a new [`MultiAttributionSpan`].
    pub const fn new(attributions: Vec<Attribution>, range: Range<usize>) -> Self {
        Self {
            attributions,
            range,
        }
    }

    /// Returns the byte length of this span.
    pub const fn len(&self) -> usize {
        self.range.end.saturating_sub(self.range.start)
    }

    /// Returns `true` if this span covers zero bytes.
    pub const fn is_empty(&self) -> bool {
        self.range.start >= self.range.end
    }

    /// Returns `true` if `attribution` is active across this span.
    pub fn contains(&self, attribution: &Attribution) -> bool {
        self.attributions
            .iter()
            .any(|existing| existing == attribution)
    }

    /// Returns `true` if any active attribution in this span has the given `id`.
    pub fn has_id(&self, id: &str) -> bool {
        self.attributions.iter().any(|existing| existing.id() == id)
    }
}

/// Whether a [`SpanMarker`] opens or closes an attribution span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpanMarkerType {
    /// Closes an attribution span at its exclusive end byte offset.
    ///
    /// Ordered before [`Self::Start`] so that at a shared boundary between two
    /// touching half-open spans (`0..5` and `5..10`), the ending span closes
    /// before the starting span opens.
    End,
    /// Opens an attribution span at its inclusive start byte offset.
    Start,
}

/// A boundary marker representing the start or end of a single [`AttributionSpan`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpanMarker {
    /// The attribution whose span starts or ends at [`Self::offset`].
    pub attribution: Attribution,
    /// The UTF-8 byte offset of the boundary.
    pub offset: usize,
    /// Whether this marker starts or ends the span.
    pub marker_type: SpanMarkerType,
}

/// All attribution boundary transitions occurring at a single UTF-8 byte offset.
///
/// Returned in strictly ascending [`Self::offset`] order by
/// [`AttributedSpans::attribution_events`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AttributionEvent {
    /// The UTF-8 byte offset at which these transitions occur.
    pub offset: usize,
    /// Attributions whose spans end at [`Self::offset`], ordered by ID.
    pub ending: Vec<Attribution>,
    /// Attributions whose spans start at [`Self::offset`], ordered by ID.
    pub starting: Vec<Attribution>,
}

/// Returns `true` if two attributions are mutually mergeable.
fn can_merge(a: &Attribution, b: &Attribution) -> bool {
    a.can_merge_with(b) && b.can_merge_with(a)
}

type SpanMap = BTreeMap<String, Arc<[AttributionSpan]>>;

static EMPTY_SPAN_MAP: SpanMap = BTreeMap::new();

/// Immutable collection of semantic attribution spans indexed by UTF-8 byte offsets.
///
/// Spans with different [`Attribution::id`] values may overlap freely. Spans
/// with the same ID are kept sorted and non-overlapping.
///
/// All transformation methods leave `self` unchanged and return a new
/// [`AttributedSpans`], sharing unmodified data via reference counting. Cloning
/// an [`AttributedSpans`] is $O(1)$.
#[must_use = "AttributedSpans is immutable; transformation methods return a new AttributedSpans"]
#[derive(Default, Clone)]
pub struct AttributedSpans {
    /// Per-ID sorted, non-overlapping, non-empty spans.
    ///
    /// Invariants:
    /// - `None` if and only if the collection contains no spans.
    /// - Every `Arc<[AttributionSpan]>` is non-empty.
    /// - Every span satisfies `span.range.start < span.range.end`.
    /// - Consecutive spans satisfy `spans[i].range.end <= spans[i + 1].range.start`.
    /// - Every span under key `id` satisfies `span.attribution.id() == id`.
    spans_by_id: Option<Arc<SpanMap>>,
}

impl AttributedSpans {
    /// Creates an empty [`AttributedSpans`] collection.
    pub const fn new() -> Self {
        Self { spans_by_id: None }
    }

    /// Builds an [`AttributedSpans`] collection from an iterator of [`AttributionSpan`]s.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if any span has
    /// `start > end`, or [`AttributedTextError::ConflictingAttribution`] if two
    /// spans with the same ID overlap without being mergeable.
    pub fn from_spans(
        spans: impl IntoIterator<Item = AttributionSpan>,
    ) -> Result<Self, AttributedTextError> {
        let mut mutable: BTreeMap<String, Vec<AttributionSpan>> = BTreeMap::new();
        let options = AddAttributionOptions::default();
        for span in spans {
            if span.range.start > span.range.end {
                return Err(AttributedTextError::InvalidRange {
                    range: span.range,
                    len: None,
                });
            }
            if span.range.start == span.range.end {
                continue;
            }
            let id = span.attribution.id().to_owned();
            let entry = mutable.entry(id).or_default();
            *entry = add_attribution_to_slice(entry, span.attribution, span.range, options)?;
        }
        Ok(Self::from_vec_map(mutable))
    }

    fn from_map(map: SpanMap) -> Self {
        if map.is_empty() {
            Self::new()
        } else {
            Self {
                spans_by_id: Some(Arc::new(map)),
            }
        }
    }

    pub(crate) fn from_vec_map(mutable: BTreeMap<String, Vec<AttributionSpan>>) -> Self {
        let map: SpanMap = mutable
            .into_iter()
            .filter(|(_, spans)| !spans.is_empty())
            .map(|(id, spans)| (id, Arc::from(spans)))
            .collect();
        Self::from_map(map)
    }

    fn map(&self) -> &SpanMap {
        self.spans_by_id.as_deref().unwrap_or(&EMPTY_SPAN_MAP)
    }

    fn clone_map(&self) -> SpanMap {
        self.spans_by_id.as_deref().map_or_default(|map| {
            map.iter()
                .map(|(k, v)| (k.clone(), Arc::clone(v)))
                .collect()
        })
    }

    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        match (&self.spans_by_id, &other.spans_by_id) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Returns `true` if no attribution spans are stored.
    pub const fn is_empty(&self) -> bool {
        self.spans_by_id.is_none()
    }

    /// Returns the total number of individual [`AttributionSpan`] entries across
    /// all attribution IDs.
    pub fn span_count(&self) -> usize {
        self.map().values().map(|spans| spans.len()).sum()
    }

    /// Iterates over all stored [`AttributionSpan`]s in deterministic
    /// `(attribution.id(), range.start)` order.
    pub fn iter(&self) -> impl Iterator<Item = &AttributionSpan> {
        self.map().values().flat_map(|spans| spans.iter())
    }

    /// Returns all sorted, non-overlapping spans stored under `id`.
    pub fn spans_for_id(&self, id: &str) -> &[AttributionSpan] {
        self.map().get(id).map_or(&[], AsRef::as_ref)
    }

    /// Returns `true` if `attribution` is active at `offset`.
    pub fn has_attribution_at(&self, offset: usize, attribution: &Attribution) -> bool {
        self.span_at(offset, attribution).is_some()
    }

    /// Returns `true` if any attribution active at `offset` satisfies `predicate`.
    pub fn has_attribution_matching_at(
        &self,
        offset: usize,
        mut predicate: impl FnMut(&Attribution) -> bool,
    ) -> bool {
        self.map()
            .values()
            .filter_map(|spans| find_span_at(spans, offset))
            .any(|span| predicate(&span.attribution))
    }

    /// Returns `true` if every byte offset in `range` is covered by **all** of
    /// `attributions`.
    ///
    /// Returns `true` if `attributions` is empty. If `attributions` is non-empty
    /// and `range` is empty (`start >= end`), returns `false`.
    pub fn has_attributions_within(
        &self,
        range: Range<usize>,
        attributions: &[Attribution],
    ) -> bool {
        if attributions.is_empty() {
            return true;
        }
        if range.start >= range.end {
            return false;
        }
        attributions.iter().all(|attribution| {
            self.map()
                .get(attribution.id())
                .is_some_and(|spans| spans_cover_range(spans, attribution, &range))
        })
    }

    /// Returns all attributions active at `offset`, ordered by [`Attribution::id`].
    pub fn attributions_at(&self, offset: usize) -> Vec<Attribution> {
        self.map()
            .values()
            .filter_map(|spans| find_span_at(spans, offset))
            .map(|span| span.attribution.clone())
            .collect()
    }

    /// Returns all attributions active at `offset` matching `predicate`, ordered
    /// by [`Attribution::id`].
    pub fn attributions_matching_at(
        &self,
        offset: usize,
        mut predicate: impl FnMut(&Attribution) -> bool,
    ) -> Vec<Attribution> {
        self.map()
            .values()
            .filter_map(|spans| find_span_at(spans, offset))
            .filter(|span| predicate(&span.attribution))
            .map(|span| span.attribution.clone())
            .collect()
    }

    /// Returns all distinct attributions that overlap `range` at any offset,
    /// ordered deterministically by `(id, first appearance)`.
    pub fn attributions_in_range(&self, range: Range<usize>) -> Vec<Attribution> {
        if range.start >= range.end {
            return Vec::new();
        }
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        for spans in self.map().values() {
            let start_idx = spans.partition_point(|span| span.range.end <= range.start);
            for span in spans.get(start_idx..).unwrap_or(&[]) {
                if span.range.start >= range.end {
                    break;
                }
                if seen.insert(span.attribution.clone()) {
                    result.push(span.attribution.clone());
                }
            }
        }
        result
    }

    /// Returns all attributions that continuously cover the entire `range`,
    /// ordered by [`Attribution::id`].
    ///
    /// Returns an empty `Vec` if `range` is empty (`start >= end`).
    pub fn attributions_throughout(&self, range: Range<usize>) -> Vec<Attribution> {
        if range.start >= range.end {
            return Vec::new();
        }
        let mut result = Vec::new();
        for spans in self.map().values() {
            let Some(first) = find_span_at(spans, range.start) else {
                continue;
            };
            if spans_cover_range(spans, &first.attribution, &range) {
                result.push(first.attribution.clone());
            }
        }
        result
    }

    /// Returns the [`AttributionSpan`] for `attribution` covering `offset`, if any.
    pub fn span_at(&self, offset: usize, attribution: &Attribution) -> Option<&AttributionSpan> {
        let spans = self.map().get(attribution.id())?;
        find_span_at(spans, offset).filter(|span| &span.attribution == attribution)
    }

    /// Returns all spans (unclipped) that intersect `range`.
    pub fn spans_intersecting(&self, range: Range<usize>) -> Vec<AttributionSpan> {
        self.spans_matching(range, |_| true)
    }

    /// Returns all spans (unclipped) intersecting `range` whose attribution
    /// satisfies `predicate`.
    pub fn spans_matching(
        &self,
        range: Range<usize>,
        mut predicate: impl FnMut(&Attribution) -> bool,
    ) -> Vec<AttributionSpan> {
        if range.start >= range.end {
            return Vec::new();
        }
        let mut result = Vec::new();
        for spans in self.map().values() {
            let start_idx = spans.partition_point(|span| span.range.end <= range.start);
            for span in spans.get(start_idx..).unwrap_or(&[]) {
                if span.range.start >= range.end {
                    break;
                }
                if predicate(&span.attribution) {
                    result.push(span.clone());
                }
            }
        }
        result
    }

    /// Returns all start and end [`SpanMarker`]s sorted by `(offset, marker_type, id)`.
    ///
    /// At any shared offset, [`SpanMarkerType::End`] markers appear before
    /// [`SpanMarkerType::Start`] markers.
    pub fn markers(&self) -> Vec<SpanMarker> {
        let mut markers = Vec::with_capacity(self.span_count() * 2);
        for span in self.iter() {
            markers.push(SpanMarker {
                attribution: span.attribution.clone(),
                offset: span.range.start,
                marker_type: SpanMarkerType::Start,
            });
            markers.push(SpanMarker {
                attribution: span.attribution.clone(),
                offset: span.range.end,
                marker_type: SpanMarkerType::End,
            });
        }
        markers.sort_by(|a, b| {
            a.offset
                .cmp(&b.offset)
                .then_with(|| a.marker_type.cmp(&b.marker_type))
                .then_with(|| a.attribution.id().cmp(b.attribution.id()))
        });
        markers
    }

    /// Returns grouped [`AttributionEvent`]s in strictly ascending byte offset order.
    pub fn attribution_events(&self) -> Vec<AttributionEvent> {
        let mut by_offset: BTreeMap<usize, (Vec<Attribution>, Vec<Attribution>)> = BTreeMap::new();
        for span in self.iter() {
            by_offset
                .entry(span.range.start)
                .or_default()
                .1
                .push(span.attribution.clone());
            by_offset
                .entry(span.range.end)
                .or_default()
                .0
                .push(span.attribution.clone());
        }
        by_offset
            .into_iter()
            .map(|(offset, (ending, starting))| AttributionEvent {
                offset,
                ending,
                starting,
            })
            .collect()
    }

    /// Collapses all overlapping spans into a partition of `0..content_len`.
    ///
    /// Every byte in `0..content_len` belongs to exactly one returned
    /// [`MultiAttributionSpan`]. Spans extending past `content_len` are clamped
    /// to `content_len`. Returns an empty `Vec` if `content_len == 0`.
    pub fn collapse_spans(&self, content_len: usize) -> Vec<MultiAttributionSpan> {
        if content_len == 0 {
            return Vec::new();
        }

        let mut events: BTreeMap<usize, (Vec<String>, Vec<Attribution>)> = BTreeMap::new();
        for span in self.iter() {
            if span.range.start >= content_len {
                continue;
            }
            let clamped_end = span.range.end.min(content_len);
            if span.range.start >= clamped_end {
                continue;
            }
            events
                .entry(span.range.start)
                .or_default()
                .1
                .push(span.attribution.clone());
            events
                .entry(clamped_end)
                .or_default()
                .0
                .push(span.attribution.id().to_owned());
        }

        let mut collapsed = Vec::new();
        let mut active: BTreeMap<String, Attribution> = BTreeMap::new();
        let mut cursor = 0;

        for (offset, (ending_ids, starting)) in events {
            if offset > cursor {
                collapsed.push(MultiAttributionSpan::new(
                    active.values().cloned().collect(),
                    cursor..offset,
                ));
            }
            for id in ending_ids {
                active.remove(&id);
            }
            for attribution in starting {
                active.insert(attribution.id().to_owned(), attribution);
            }
            cursor = offset;
        }

        if cursor < content_len {
            collapsed.push(MultiAttributionSpan::new(
                active.values().cloned().collect(),
                cursor..content_len,
            ));
        }

        collapsed
    }

    /// Returns a new [`AttributedSpans`] with `attribution` applied over `range`
    /// using default [`AddAttributionOptions`] (`auto_merge: true`,
    /// `overwrite_conflicting: false`).
    ///
    /// Adding over an empty range (`start == end`) returns an unchanged clone.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    /// - [`AttributedTextError::ConflictingAttribution`] if an existing
    ///   incompatible attribution with the same ID overlaps `range`.
    pub fn add_attribution(
        &self,
        attribution: Attribution,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        self.add_attribution_with_options(attribution, range, AddAttributionOptions::default())
    }

    /// Returns a new [`AttributedSpans`] with `attribution` applied over `range`
    /// using custom [`AddAttributionOptions`].
    ///
    /// `self` is never modified, and untouched attribution buckets are shared
    /// with the returned collection.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    /// - [`AttributedTextError::ConflictingAttribution`] if
    ///   `options.overwrite_conflicting` is `false` and an incompatible
    ///   attribution with the same ID overlaps `range`.
    pub fn add_attribution_with_options(
        &self,
        attribution: Attribution,
        range: Range<usize>,
        options: AddAttributionOptions,
    ) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end {
            return Ok(self.clone());
        }

        let id = attribution.id().to_owned();
        let existing = self.spans_for_id(&id);
        let updated = add_attribution_to_slice(existing, attribution, range, options)?;
        if existing == updated.as_slice() {
            return Ok(self.clone());
        }

        let mut map = self.clone_map();
        map.insert(id, Arc::from(updated));
        Ok(Self::from_map(map))
    }

    /// Returns a new [`AttributedSpans`] with `attribution` removed from
    /// `range`, clipping or splitting existing spans that extend beyond `range`.
    ///
    /// Removing over an empty range (`start == end`) or where `attribution` is
    /// absent returns an unchanged clone.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    pub fn remove_attribution(
        &self,
        attribution: &Attribution,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end {
            return Ok(self.clone());
        }

        let id = attribution.id();
        let Some(existing) = self.map().get(id) else {
            return Ok(self.clone());
        };
        let Some(updated) =
            remove_from_slice(existing, &range, |candidate| candidate == attribution)
        else {
            return Ok(self.clone());
        };

        let mut map = self.clone_map();
        if updated.is_empty() {
            map.remove(id);
        } else {
            map.insert(id.to_owned(), Arc::from(updated));
        }
        Ok(Self::from_map(map))
    }

    /// Returns a new [`AttributedSpans`] with all attributions matching `id`
    /// removed from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    pub fn remove_attributions_by_id(
        &self,
        id: &str,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end {
            return Ok(self.clone());
        }

        let Some(existing) = self.map().get(id) else {
            return Ok(self.clone());
        };
        let Some(updated) = remove_from_slice(existing, &range, |_| true) else {
            return Ok(self.clone());
        };

        let mut map = self.clone_map();
        if updated.is_empty() {
            map.remove(id);
        } else {
            map.insert(id.to_owned(), Arc::from(updated));
        }
        Ok(Self::from_map(map))
    }

    /// Returns a new [`AttributedSpans`] with all attributions matching
    /// `predicate` removed from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    pub fn remove_attributions_matching(
        &self,
        range: Range<usize>,
        mut predicate: impl FnMut(&Attribution) -> bool,
    ) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end || self.is_empty() {
            return Ok(self.clone());
        }

        let mut changed = false;
        let mut new_map = BTreeMap::new();
        for (id, existing) in self.map() {
            if let Some(updated) = remove_from_slice(existing, &range, &mut predicate) {
                changed = true;
                if !updated.is_empty() {
                    new_map.insert(id.clone(), Arc::from(updated));
                }
            } else {
                new_map.insert(id.clone(), Arc::clone(existing));
            }
        }

        if !changed {
            return Ok(self.clone());
        }
        Ok(Self::from_map(new_map))
    }

    /// Returns a new [`AttributedSpans`] with **all** attributions removed
    /// within `range`, clipping or splitting spans that extend beyond `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    pub fn clear_attributions(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        self.remove_attributions_matching(range, |_| true)
    }

    /// Returns a new [`AttributedSpans`] with `attribution` toggled over `range`.
    ///
    /// If every byte in `range` already carries `attribution`, removes it from
    /// `range`; otherwise adds `attribution` to `range` (with default options).
    /// Toggling over an empty range (`start == end`) returns an unchanged clone.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    /// - [`AttributedTextError::ConflictingAttribution`] if adding `attribution`
    ///   conflicts with an incompatible span of the same ID.
    pub fn toggle_attribution(
        &self,
        attribution: Attribution,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end {
            return Ok(self.clone());
        }

        if self.has_attributions_within(range.clone(), std::slice::from_ref(&attribution)) {
            self.remove_attribution(&attribution, range)
        } else {
            self.add_attribution(attribution, range)
        }
    }

    /// Returns a new [`AttributedSpans`] with every span shifted right by
    /// `delta` bytes.
    pub fn push_back(&self, delta: usize) -> Self {
        if delta == 0 || self.is_empty() {
            return self.clone();
        }
        let mut new_map = BTreeMap::new();
        for (id, spans) in self.map() {
            let shifted: Vec<AttributionSpan> = spans
                .iter()
                .map(|span| {
                    AttributionSpan::new(
                        span.attribution.clone(),
                        (span.range.start + delta)..(span.range.end + delta),
                    )
                })
                .collect();
            new_map.insert(id.clone(), Arc::from(shifted));
        }
        Self::from_map(new_map)
    }

    /// Returns a new [`AttributedSpans`] with a `count`-byte gap opened at
    /// `offset`, splitting any span crossing `offset` and shifting everything
    /// at or after `offset` right by `count`.
    ///
    /// In the returned collection, no span overlaps `offset..(offset + count)`.
    pub fn push_back_from(&self, offset: usize, count: usize) -> Self {
        if count == 0 || self.is_empty() {
            return self.clone();
        }

        let mut changed = false;
        let mut new_map = BTreeMap::new();
        for (id, spans) in self.map() {
            if spans.last().is_none_or(|last| last.range.end <= offset) {
                new_map.insert(id.clone(), Arc::clone(spans));
                continue;
            }
            changed = true;
            let mut updated = Vec::with_capacity(spans.len() + 1);
            for span in spans.iter() {
                if span.range.end <= offset {
                    updated.push(span.clone());
                } else if span.range.start >= offset {
                    updated.push(AttributionSpan::new(
                        span.attribution.clone(),
                        (span.range.start + count)..(span.range.end + count),
                    ));
                } else {
                    // Strictly crosses `offset`: split into left and shifted right.
                    updated.push(AttributionSpan::new(
                        span.attribution.clone(),
                        span.range.start..offset,
                    ));
                    updated.push(AttributionSpan::new(
                        span.attribution.clone(),
                        (offset + count)..(span.range.end + count),
                    ));
                }
            }
            new_map.insert(id.clone(), Arc::from(updated));
        }

        if !changed {
            return self.clone();
        }
        Self::from_map(new_map)
    }

    /// Returns a new [`AttributedSpans`] with spans strictly crossing `offset`
    /// expanded by `count` bytes and spans starting at or after `offset`
    /// shifted right by `count` bytes.
    pub fn expand_at(&self, offset: usize, count: usize) -> Self {
        if count == 0 || self.is_empty() {
            return self.clone();
        }

        let mut changed = false;
        let mut new_map = BTreeMap::new();
        for (id, spans) in self.map() {
            if spans.last().is_none_or(|last| last.range.end <= offset) {
                new_map.insert(id.clone(), Arc::clone(spans));
                continue;
            }
            changed = true;
            let updated: Vec<AttributionSpan> = spans
                .iter()
                .map(|span| {
                    if span.range.end <= offset {
                        span.clone()
                    } else {
                        let start = if span.range.start >= offset {
                            span.range.start + count
                        } else {
                            span.range.start
                        };
                        AttributionSpan::new(
                            span.attribution.clone(),
                            start..(span.range.end + count),
                        )
                    }
                })
                .collect();
            new_map.insert(id.clone(), Arc::from(updated));
        }

        if !changed {
            return self.clone();
        }
        Self::from_map(new_map)
    }

    /// Returns a new [`AttributedSpans`] contracted to reflect removing `range`
    /// from the underlying text.
    ///
    /// Spans fully contained in `range` are dropped, overlapping spans are
    /// clipped, trailing spans shift left by `range.len()`, and compatible
    /// spans that become touching due to the removal coalesce automatically.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    pub fn contract_range(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end || self.is_empty() {
            return Ok(self.clone());
        }

        let removed_len = range.end - range.start;
        let mut changed = false;
        let mut new_map = BTreeMap::new();

        for (id, spans) in self.map() {
            if spans
                .last()
                .is_none_or(|last| last.range.end <= range.start)
            {
                new_map.insert(id.clone(), Arc::clone(spans));
                continue;
            }
            changed = true;

            let mut updated: Vec<AttributionSpan> = Vec::with_capacity(spans.len());
            let mut prev_orig_end: Option<usize> = None;

            for span in spans.iter() {
                let orig_start = span.range.start;
                let orig_end = span.range.end;

                let new_range = if orig_end <= range.start {
                    orig_start..orig_end
                } else if orig_start >= range.end {
                    (orig_start - removed_len)..(orig_end - removed_len)
                } else {
                    let new_start = orig_start.min(range.start);
                    let new_end = if orig_end <= range.end {
                        range.start
                    } else {
                        orig_end - removed_len
                    };
                    if new_start >= new_end {
                        continue;
                    }
                    new_start..new_end
                };

                let should_coalesce = updated.last().is_some_and(|prev| {
                    let gap_was_collapsed = prev_orig_end.is_some_and(|prev_end| {
                        prev_end < orig_start
                            || (range.start < orig_start && orig_start < range.end)
                    });
                    gap_was_collapsed
                        && prev.range.end == new_range.start
                        && can_merge(&prev.attribution, &span.attribution)
                });

                if should_coalesce && let Some(prev) = updated.last_mut() {
                    prev.range.end = new_range.end;
                } else {
                    updated.push(AttributionSpan::new(span.attribution.clone(), new_range));
                }
                prev_orig_end = Some(orig_end);
            }

            if !updated.is_empty() {
                new_map.insert(id.clone(), Arc::from(updated));
            }
        }

        if !changed {
            return Ok(self.clone());
        }
        Ok(Self::from_map(new_map))
    }

    /// Copies all spans intersecting `range`, clipped to `range` and rebased so
    /// that `range.start` becomes `0`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`.
    pub fn copy_region(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange { range, len: None });
        }
        if range.start == range.end || self.is_empty() {
            return Ok(Self::new());
        }

        let mut copied = BTreeMap::new();
        for (id, spans) in self.map() {
            let start_idx = spans.partition_point(|span| span.range.end <= range.start);
            let mut clipped = Vec::new();
            for span in spans.get(start_idx..).unwrap_or(&[]) {
                if span.range.start >= range.end {
                    break;
                }
                let start = span.range.start.max(range.start) - range.start;
                let end = span.range.end.min(range.end) - range.start;
                if start < end {
                    clipped.push(AttributionSpan::new(span.attribution.clone(), start..end));
                }
            }
            if !clipped.is_empty() {
                copied.insert(id.clone(), Arc::from(clipped));
            }
        }

        Ok(Self::from_map(copied))
    }

    /// Returns a new [`AttributedSpans`] with `other`'s spans spliced into a
    /// cleared gap `offset..(offset + other_len)` inside `self`, merging
    /// compatible touching spans at the left and right splice boundaries when
    /// `auto_merge` is `true`.
    ///
    /// Callers must ensure no existing spans in `self` overlap
    /// `offset..(offset + other_len)` (for example, by calling
    /// [`Self::push_back_from`] first, or appending at the end of the text).
    pub(crate) fn splice_into_gap(&self, offset: usize, other: &Self, auto_merge: bool) -> Self {
        if other.is_empty() {
            return self.clone();
        }
        if self.is_empty() {
            return other.push_back(offset);
        }

        let mut map = self.clone_map();
        for (id, other_spans) in other.map() {
            let mut entry = map.get(id).map_or_else(Vec::new, |spans| spans.to_vec());
            splice_span_slice(&mut entry, offset, other_spans, auto_merge);
            if !entry.is_empty() {
                map.insert(id.clone(), Arc::from(entry));
            }
        }
        Self::from_map(map)
    }

    /// Splices `other`'s spans into a mutable builder span map at `offset`.
    pub(crate) fn splice_into_vec_map(
        target: &mut BTreeMap<String, Vec<AttributionSpan>>,
        offset: usize,
        other: &Self,
        auto_merge: bool,
    ) {
        for (id, other_spans) in other.map() {
            let entry = target.entry(id.clone()).or_default();
            splice_span_slice(entry, offset, other_spans, auto_merge);
        }
    }
}

impl PartialEq for AttributedSpans {
    fn eq(&self, other: &Self) -> bool {
        match (&self.spans_by_id, &other.spans_by_id) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        }
    }
}

impl Eq for AttributedSpans {}

impl Hash for AttributedSpans {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.map().hash(state);
    }
}

impl fmt::Debug for AttributedSpans {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttributedSpans")
            .field("spans_by_id", self.map())
            .finish()
    }
}

/// Binary-searches a sorted, non-overlapping span slice for the span covering `offset`.
fn find_span_at(spans: &[AttributionSpan], offset: usize) -> Option<&AttributionSpan> {
    let idx = spans.partition_point(|span| span.range.end <= offset);
    spans
        .get(idx)
        .filter(|span| span.range.start <= offset && offset < span.range.end)
}

/// Returns `true` if `spans` continuously cover every byte in `range` with `attribution`.
fn spans_cover_range(
    spans: &[AttributionSpan],
    attribution: &Attribution,
    range: &Range<usize>,
) -> bool {
    let mut cursor = range.start;
    let start_idx = spans.partition_point(|span| span.range.end <= range.start);
    for span in spans.get(start_idx..).unwrap_or(&[]) {
        if span.range.start > cursor {
            return false;
        }
        if &span.attribution == attribution {
            cursor = cursor.max(span.range.end);
            if cursor >= range.end {
                return true;
            }
        }
    }
    cursor >= range.end
}

/// Builds a new sorted, non-overlapping span vector with `attribution` applied
/// over `range`, validating conflicts before allocating when
/// `options.overwrite_conflicting` is `false`.
fn add_attribution_to_slice(
    existing: &[AttributionSpan],
    attribution: Attribution,
    range: Range<usize>,
    options: AddAttributionOptions,
) -> Result<Vec<AttributionSpan>, AttributedTextError> {
    // Phase 1: Validate conflicts before allocating.
    if !options.overwrite_conflicting {
        let start_idx = existing.partition_point(|span| span.range.end <= range.start);
        for span in existing.get(start_idx..).unwrap_or(&[]) {
            if span.range.start >= range.end {
                break;
            }
            if !can_merge(&span.attribution, &attribution) {
                let conflict_start = span.range.start.max(range.start);
                let conflict_end = span.range.end.min(range.end);
                return Err(AttributedTextError::ConflictingAttribution {
                    existing: span.attribution.clone(),
                    new: attribution,
                    conflict_range: conflict_start..conflict_end,
                });
            }
        }
    }

    // Phase 2: Build the updated sorted, non-overlapping span list.
    let mut updated = Vec::with_capacity(existing.len() + 2);
    let mut merged_start = range.start;
    let mut merged_end = range.end;
    let mut inserted = false;

    for span in existing {
        if span.range.end < range.start {
            updated.push(span.clone());
        } else if span.range.end == range.start {
            if options.auto_merge && can_merge(&span.attribution, &attribution) {
                merged_start = span.range.start;
            } else {
                updated.push(span.clone());
            }
        } else if span.range.start < range.end {
            // Overlaps `range`.
            if can_merge(&span.attribution, &attribution) {
                merged_start = merged_start.min(span.range.start);
                merged_end = merged_end.max(span.range.end);
            } else {
                // `options.overwrite_conflicting` was verified in Phase 1.
                if span.range.start < range.start {
                    updated.push(AttributionSpan::new(
                        span.attribution.clone(),
                        span.range.start..range.start,
                    ));
                }
                if span.range.end > range.end {
                    if !inserted {
                        updated.push(AttributionSpan::new(
                            attribution.clone(),
                            merged_start..merged_end,
                        ));
                        inserted = true;
                    }
                    updated.push(AttributionSpan::new(
                        span.attribution.clone(),
                        range.end..span.range.end,
                    ));
                }
            }
        } else if span.range.start == range.end {
            if options.auto_merge && can_merge(&span.attribution, &attribution) {
                merged_end = span.range.end;
            } else {
                if !inserted {
                    updated.push(AttributionSpan::new(
                        attribution.clone(),
                        merged_start..merged_end,
                    ));
                    inserted = true;
                }
                updated.push(span.clone());
            }
        } else {
            if !inserted {
                updated.push(AttributionSpan::new(
                    attribution.clone(),
                    merged_start..merged_end,
                ));
                inserted = true;
            }
            updated.push(span.clone());
        }
    }

    if !inserted {
        updated.push(AttributionSpan::new(attribution, merged_start..merged_end));
    }

    Ok(updated)
}

/// Clips or splits matching spans in `spans` around `range`.
///
/// Returns `None` if no span in `spans` was modified.
fn remove_from_slice(
    spans: &[AttributionSpan],
    range: &Range<usize>,
    mut predicate: impl FnMut(&Attribution) -> bool,
) -> Option<Vec<AttributionSpan>> {
    let start_idx = spans.partition_point(|span| span.range.end <= range.start);
    if spans
        .get(start_idx)
        .is_none_or(|span| span.range.start >= range.end)
    {
        return None;
    }

    let mut changed = false;
    let mut updated = Vec::with_capacity(spans.len() + 1);
    for span in spans {
        if span.range.end <= range.start
            || span.range.start >= range.end
            || !predicate(&span.attribution)
        {
            updated.push(span.clone());
        } else {
            changed = true;
            if span.range.start < range.start {
                updated.push(AttributionSpan::new(
                    span.attribution.clone(),
                    span.range.start..range.start,
                ));
            }
            if span.range.end > range.end {
                updated.push(AttributionSpan::new(
                    span.attribution.clone(),
                    range.end..span.range.end,
                ));
            }
        }
    }
    changed.then_some(updated)
}

/// Splices shifted `other_spans` into `entry` at `offset`, coalescing touching
/// compatible boundaries when `auto_merge` is `true`.
fn splice_span_slice(
    entry: &mut Vec<AttributionSpan>,
    offset: usize,
    other_spans: &[AttributionSpan],
    auto_merge: bool,
) {
    let shifted: Vec<AttributionSpan> = other_spans
        .iter()
        .map(|span| {
            AttributionSpan::new(
                span.attribution.clone(),
                (span.range.start + offset)..(span.range.end + offset),
            )
        })
        .collect();

    if shifted.is_empty() {
        return;
    }

    let split_idx = entry.partition_point(|span| span.range.end <= offset);
    let tail = entry.split_off(split_idx);

    // Append `shifted`, coalescing the left boundary if eligible.
    let mut shifted_iter = shifted.into_iter();
    if let Some(first) = shifted_iter.next() {
        let merge_left = auto_merge
            && entry.last().is_some_and(|prev| {
                prev.range.end == first.range.start
                    && can_merge(&prev.attribution, &first.attribution)
            });
        if merge_left && let Some(prev) = entry.last_mut() {
            prev.range.end = first.range.end;
        } else {
            entry.push(first);
        }
        entry.extend(shifted_iter);
    }

    // Re-append `tail`, coalescing the right boundary if eligible.
    let mut tail_iter = tail.into_iter();
    if let Some(first_tail) = tail_iter.next() {
        let merge_right = auto_merge
            && entry.last().is_some_and(|prev| {
                prev.range.end == first_tail.range.start
                    && can_merge(&prev.attribution, &first_tail.attribution)
            });
        if merge_right && let Some(prev) = entry.last_mut() {
            prev.range.end = first_tail.range.end;
        } else {
            entry.push(first_tail);
        }
        entry.extend(tail_iter);
    }
}
