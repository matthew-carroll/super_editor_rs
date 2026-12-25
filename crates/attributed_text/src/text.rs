//! [`AttributedText`], inline element views, coordinate conversions, and builder API.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::{
    AddAttributionOptions, AttributedSpans, AttributedTextError, Attribution, AttributionEvent,
    AttributionSpan, MultiAttributionSpan, PLACEHOLDER_CHAR, PLACEHOLDER_UTF8_LEN, Placeholder,
    SpanMarker,
};

/// A single logical item at a byte offset in an [`AttributedText`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextElement<'a> {
    /// A regular Unicode scalar value (`char`).
    Char(char),
    /// An embedded non-text [`Placeholder`] (occupying [`PLACEHOLDER_CHAR`] in
    /// the backing string).
    Placeholder(&'a Placeholder),
}

static EMPTY_PLACEHOLDERS: BTreeMap<usize, Placeholder> = BTreeMap::new();

/// Immutable plain UTF-8 text paired with semantic [`AttributedSpans`] and
/// optional inline [`Placeholder`] objects.
///
/// All transformation methods leave `self` unchanged and return a new
/// [`AttributedText`], sharing unchanged text, spans, and placeholders via
/// reference counting. Cloning an [`AttributedText`] is $O(1)$.
///
/// # Indexing model
///
/// All byte indices and ranges (`Range<usize>`) are **half-open UTF-8 byte
/// offsets** into [`Self::as_str_with_placeholders`]. Each inline
/// [`Placeholder`] occupies one [`PLACEHOLDER_CHAR`] (`'\u{FFFC}'`, 3 UTF-8
/// bytes, 1 `char`, 1 UTF-16 code unit).
///
/// For interoperability with platform IMEs and text APIs (Apple `NSRange` /
/// `UTF-16`, Android `Spannable`, Windows Win32/DirectWrite), use
/// [`Self::utf8_to_utf16`], [`Self::utf16_to_utf8`], [`Self::utf8_to_char`],
/// and [`Self::char_to_utf8`].
#[must_use = "AttributedText is immutable; transformation methods return a new AttributedText"]
#[derive(Default, Clone)]
pub struct AttributedText {
    text_with_placeholders: Option<Arc<str>>,
    spans: AttributedSpans,
    placeholders: Option<Arc<BTreeMap<usize, Placeholder>>>,
}

impl AttributedText {
    /// Creates an empty [`AttributedText`].
    pub const fn empty() -> Self {
        Self {
            text_with_placeholders: None,
            spans: AttributedSpans::new(),
            placeholders: None,
        }
    }

    /// Creates a new [`AttributedText`] containing plain text with no
    /// attributions or placeholders.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            text_with_placeholders: (!text.is_empty()).then(|| Arc::from(text)),
            spans: AttributedSpans::new(),
            placeholders: None,
        }
    }

    /// Creates an [`AttributedText`] from plain text and an existing
    /// [`AttributedSpans`] collection.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if any span exceeds the
    /// byte length of `text`, or [`AttributedTextError::InvalidUtf8Boundary`]
    /// if any span start or end does not lie on a UTF-8 character boundary.
    pub fn with_spans(
        text: impl Into<String>,
        spans: AttributedSpans,
    ) -> Result<Self, AttributedTextError> {
        let text = text.into();
        for span in spans.iter() {
            validate_range_in_str(&text, &span.range)?;
        }
        Ok(Self {
            text_with_placeholders: (!text.is_empty()).then(|| Arc::from(text)),
            spans,
            placeholders: None,
        })
    }

    fn from_parts(
        text: String,
        spans: AttributedSpans,
        placeholders: BTreeMap<usize, Placeholder>,
    ) -> Self {
        Self {
            text_with_placeholders: (!text.is_empty()).then(|| Arc::from(text)),
            spans,
            placeholders: (!placeholders.is_empty()).then(|| Arc::new(placeholders)),
        }
    }

    fn clone_text(&self) -> Option<Arc<str>> {
        self.text_with_placeholders.as_ref().map(Arc::clone)
    }

    fn clone_placeholders(&self) -> Option<Arc<BTreeMap<usize, Placeholder>>> {
        self.placeholders.as_ref().map(Arc::clone)
    }

    fn with_same_text_and_placeholders(&self, spans: AttributedSpans) -> Self {
        if self.spans.ptr_eq(&spans) {
            return self.clone();
        }
        Self {
            text_with_placeholders: self.clone_text(),
            spans,
            placeholders: self.clone_placeholders(),
        }
    }

    /// Returns an [`AttributedTextBuilder`] for fluently assembling rich text
    /// and inline placeholders.
    pub const fn builder() -> AttributedTextBuilder {
        AttributedTextBuilder::new()
    }

    /// Returns the raw backing UTF-8 string, including a [`PLACEHOLDER_CHAR`]
    /// (`'\u{FFFC}'`) at every inline placeholder position.
    pub fn as_str_with_placeholders(&self) -> &str {
        self.text_with_placeholders.as_deref().unwrap_or("")
    }

    /// Returns the plain text with all registered inline placeholders omitted.
    ///
    /// Borrows directly from `self` without allocating when there are no
    /// placeholders.
    pub fn to_plain_text(&self) -> Cow<'_, str> {
        self.to_plain_text_with_replacement("")
    }

    /// Returns the plain text with each registered inline placeholder replaced
    /// by `replacement`.
    ///
    /// Borrows directly from `self` without allocating when there are no
    /// placeholders.
    pub fn to_plain_text_with_replacement(&self, replacement: &str) -> Cow<'_, str> {
        let text = self.as_str_with_placeholders();
        let Some(placeholders) = self.placeholders.as_deref() else {
            return Cow::Borrowed(text);
        };

        let mut output = String::with_capacity(text.len());
        let mut cursor = 0;
        for &offset in placeholders.keys() {
            if let Some(chunk) = text.get(cursor..offset) {
                output.push_str(chunk);
            }
            output.push_str(replacement);
            cursor = offset + PLACEHOLDER_UTF8_LEN;
        }
        if let Some(tail) = text.get(cursor..) {
            output.push_str(tail);
        }
        Cow::Owned(output)
    }

    /// Returns the UTF-8 byte length of [`Self::as_str_with_placeholders`].
    pub fn byte_len(&self) -> usize {
        self.as_str_with_placeholders().len()
    }

    /// Returns the number of Unicode scalar values (`char`s), counting each
    /// placeholder as `1`.
    pub fn char_len(&self) -> usize {
        self.as_str_with_placeholders().chars().count()
    }

    /// Returns the number of UTF-16 code units, counting each placeholder as
    /// `1` and each non-BMP scalar (such as emoji) as `2`.
    pub fn utf16_len(&self) -> usize {
        self.as_str_with_placeholders().encode_utf16().count()
    }

    /// Returns `true` if the text contains no characters or placeholders.
    pub const fn is_empty(&self) -> bool {
        self.text_with_placeholders.is_none()
    }

    /// Returns a read-only reference to the underlying [`AttributedSpans`].
    pub const fn spans(&self) -> &AttributedSpans {
        &self.spans
    }

    /// Returns all inline placeholders keyed by their UTF-8 byte offset.
    pub fn placeholders(&self) -> &BTreeMap<usize, Placeholder> {
        self.placeholders.as_deref().unwrap_or(&EMPTY_PLACEHOLDERS)
    }

    /// Returns `true` if this text contains at least one inline placeholder.
    pub const fn has_placeholders(&self) -> bool {
        self.placeholders.is_some()
    }

    /// Returns the inline [`Placeholder`] at `byte_offset`, if one exists there.
    pub fn placeholder_at(&self, byte_offset: usize) -> Option<&Placeholder> {
        self.placeholders().get(&byte_offset)
    }

    /// Returns the [`TextElement`] (either a [`char`] or an inline
    /// [`Placeholder`]) starting at `byte_offset`.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset >= self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` does not
    ///   lie on a UTF-8 character boundary.
    pub fn element_at(&self, byte_offset: usize) -> Result<TextElement<'_>, AttributedTextError> {
        let text = self.as_str_with_placeholders();
        let len = text.len();
        if byte_offset >= len {
            return Err(AttributedTextError::OffsetOutOfBounds {
                offset: byte_offset,
                len,
            });
        }
        if !text.is_char_boundary(byte_offset) {
            return Err(AttributedTextError::InvalidUtf8Boundary {
                offset: byte_offset,
            });
        }
        if let Some(placeholder) = self.placeholders().get(&byte_offset) {
            return Ok(TextElement::Placeholder(placeholder));
        }
        text.get(byte_offset..)
            .and_then(|slice| slice.chars().next())
            .map(TextElement::Char)
            .ok_or(AttributedTextError::OffsetOutOfBounds {
                offset: byte_offset,
                len,
            })
    }

    // -----------------------------------------------------------------------
    // Coordinate conversions (UTF-8 <-> UTF-16 <-> char)
    // -----------------------------------------------------------------------

    /// Converts a UTF-8 byte offset (`0..=self.byte_len()`) into a UTF-16
    /// code-unit offset.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    pub fn utf8_to_utf16(&self, byte_offset: usize) -> Result<usize, AttributedTextError> {
        self.validate_offset(byte_offset)?;
        let prefix = self.as_str_with_placeholders().get(..byte_offset).ok_or(
            AttributedTextError::InvalidUtf8Boundary {
                offset: byte_offset,
            },
        )?;
        Ok(prefix.encode_utf16().count())
    }

    /// Converts a UTF-16 code-unit offset (`0..=self.utf16_len()`) into a UTF-8
    /// byte offset.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidUtf16Offset`] if `utf16_offset` is
    /// out of bounds or falls in the middle of a UTF-16 surrogate pair.
    pub fn utf16_to_utf8(&self, utf16_offset: usize) -> Result<usize, AttributedTextError> {
        let mut utf16_acc = 0;
        for (byte_idx, ch) in self.as_str_with_placeholders().char_indices() {
            if utf16_acc == utf16_offset {
                return Ok(byte_idx);
            }
            if utf16_acc > utf16_offset {
                return Err(AttributedTextError::InvalidUtf16Offset {
                    offset: utf16_offset,
                    utf16_len: self.utf16_len(),
                });
            }
            utf16_acc += ch.len_utf16();
        }
        if utf16_acc == utf16_offset {
            Ok(self.byte_len())
        } else {
            Err(AttributedTextError::InvalidUtf16Offset {
                offset: utf16_offset,
                utf16_len: utf16_acc,
            })
        }
    }

    /// Converts a UTF-8 byte offset (`0..=self.byte_len()`) into a `char`
    /// (Unicode scalar) offset.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    pub fn utf8_to_char(&self, byte_offset: usize) -> Result<usize, AttributedTextError> {
        self.validate_offset(byte_offset)?;
        let prefix = self.as_str_with_placeholders().get(..byte_offset).ok_or(
            AttributedTextError::InvalidUtf8Boundary {
                offset: byte_offset,
            },
        )?;
        Ok(prefix.chars().count())
    }

    /// Converts a `char` (Unicode scalar) offset (`0..=self.char_len()`) into a
    /// UTF-8 byte offset.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidCharOffset`] if `char_offset > self.char_len()`.
    pub fn char_to_utf8(&self, char_offset: usize) -> Result<usize, AttributedTextError> {
        let mut count = 0;
        for (byte_idx, _) in self.as_str_with_placeholders().char_indices() {
            if count == char_offset {
                return Ok(byte_idx);
            }
            count += 1;
        }
        if count == char_offset {
            Ok(self.byte_len())
        } else {
            Err(AttributedTextError::InvalidCharOffset {
                offset: char_offset,
                char_len: count,
            })
        }
    }

    /// Converts a half-open UTF-8 byte range into a half-open UTF-16 code-unit range.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn utf8_range_to_utf16(
        &self,
        range: Range<usize>,
    ) -> Result<Range<usize>, AttributedTextError> {
        self.validate_range(&range)?;
        let start = self.utf8_to_utf16(range.start)?;
        let end = self.utf8_to_utf16(range.end)?;
        Ok(start..end)
    }

    /// Converts a half-open UTF-16 code-unit range into a half-open UTF-8 byte range.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`,
    /// or [`AttributedTextError::InvalidUtf16Offset`] if either endpoint is out
    /// of bounds or inside a surrogate pair.
    pub fn utf16_range_to_utf8(
        &self,
        range: Range<usize>,
    ) -> Result<Range<usize>, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange {
                range,
                len: Some(self.utf16_len()),
            });
        }
        let start = self.utf16_to_utf8(range.start)?;
        let end = self.utf16_to_utf8(range.end)?;
        Ok(start..end)
    }

    /// Converts a half-open UTF-8 byte range into a half-open `char` range.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn utf8_range_to_char(
        &self,
        range: Range<usize>,
    ) -> Result<Range<usize>, AttributedTextError> {
        self.validate_range(&range)?;
        let start = self.utf8_to_char(range.start)?;
        let end = self.utf8_to_char(range.end)?;
        Ok(start..end)
    }

    /// Converts a half-open `char` range into a half-open UTF-8 byte range.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if `range.start > range.end`,
    /// or [`AttributedTextError::InvalidCharOffset`] if either endpoint is out
    /// of bounds.
    pub fn char_range_to_utf8(
        &self,
        range: Range<usize>,
    ) -> Result<Range<usize>, AttributedTextError> {
        if range.start > range.end {
            return Err(AttributedTextError::InvalidRange {
                range,
                len: Some(self.char_len()),
            });
        }
        let start = self.char_to_utf8(range.start)?;
        let end = self.char_to_utf8(range.end)?;
        Ok(start..end)
    }

    // -----------------------------------------------------------------------
    // Attribution queries
    // -----------------------------------------------------------------------

    /// Returns `true` if `attribution` is active at `byte_offset`.
    pub fn has_attribution_at(&self, byte_offset: usize, attribution: &Attribution) -> bool {
        self.spans.has_attribution_at(byte_offset, attribution)
    }

    /// Returns `true` if any attribution active at `byte_offset` satisfies `predicate`.
    pub fn has_attribution_matching_at(
        &self,
        byte_offset: usize,
        predicate: impl FnMut(&Attribution) -> bool,
    ) -> bool {
        self.spans
            .has_attribution_matching_at(byte_offset, predicate)
    }

    /// Returns `true` if every byte in `range` carries all of `attributions`.
    pub fn has_attributions_within(
        &self,
        range: Range<usize>,
        attributions: &[Attribution],
    ) -> bool {
        self.spans.has_attributions_within(range, attributions)
    }

    /// Returns all attributions active at `byte_offset`, ordered by ID.
    pub fn attributions_at(&self, byte_offset: usize) -> Vec<Attribution> {
        self.spans.attributions_at(byte_offset)
    }

    /// Returns all attributions active at `byte_offset` matching `predicate`.
    pub fn attributions_matching_at(
        &self,
        byte_offset: usize,
        predicate: impl FnMut(&Attribution) -> bool,
    ) -> Vec<Attribution> {
        self.spans.attributions_matching_at(byte_offset, predicate)
    }

    /// Returns all distinct attributions overlapping `range` at any point.
    pub fn attributions_in_range(&self, range: Range<usize>) -> Vec<Attribution> {
        self.spans.attributions_in_range(range)
    }

    /// Returns all attributions continuously covering the entire `range`.
    pub fn attributions_throughout(&self, range: Range<usize>) -> Vec<Attribution> {
        self.spans.attributions_throughout(range)
    }

    /// Returns the [`AttributionSpan`] for `attribution` covering `byte_offset`, if any.
    pub fn span_at(
        &self,
        byte_offset: usize,
        attribution: &Attribution,
    ) -> Option<&AttributionSpan> {
        self.spans.span_at(byte_offset, attribution)
    }

    /// Returns all unclipped spans intersecting `range`.
    pub fn spans_intersecting(&self, range: Range<usize>) -> Vec<AttributionSpan> {
        self.spans.spans_intersecting(range)
    }

    /// Returns all unclipped spans intersecting `range` whose attribution
    /// matches `predicate`.
    pub fn spans_matching(
        &self,
        range: Range<usize>,
        predicate: impl FnMut(&Attribution) -> bool,
    ) -> Vec<AttributionSpan> {
        self.spans.spans_matching(range, predicate)
    }

    /// Returns all start/end [`SpanMarker`]s sorted by `(offset, marker_type, id)`.
    pub fn markers(&self) -> Vec<SpanMarker> {
        self.spans.markers()
    }

    /// Returns grouped [`AttributionEvent`]s in ascending byte offset order.
    pub fn attribution_events(&self) -> Vec<AttributionEvent> {
        self.spans.attribution_events()
    }

    /// Collapses overlapping spans into contiguous [`MultiAttributionSpan`]s
    /// partitioning `0..self.byte_len()`.
    pub fn collapse_spans(&self) -> Vec<MultiAttributionSpan> {
        self.spans.collapse_spans(self.byte_len())
    }

    // -----------------------------------------------------------------------
    // Attribution transformations
    // -----------------------------------------------------------------------

    /// Returns a new [`AttributedText`] with `attribution` applied over `range`
    /// using default [`AddAttributionOptions`].
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::InvalidRange`] if `range.start > range.end` or
    ///   `range.end > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `range.start` or
    ///   `range.end` is not on a UTF-8 character boundary.
    /// - [`AttributedTextError::ConflictingAttribution`] if an incompatible
    ///   attribution with the same ID overlaps `range`.
    pub fn add_attribution(
        &self,
        attribution: Attribution,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        self.add_attribution_with_options(attribution, range, AddAttributionOptions::default())
    }

    /// Returns a new [`AttributedText`] with `attribution` applied over `range`
    /// using custom [`AddAttributionOptions`].
    ///
    /// `self` is never modified, and the backing text and placeholders are
    /// shared with the returned value.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::InvalidRange`] if `range.start > range.end` or
    ///   `range.end > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `range.start` or
    ///   `range.end` is not on a UTF-8 character boundary.
    /// - [`AttributedTextError::ConflictingAttribution`] if
    ///   `options.overwrite_conflicting` is `false` and an incompatible
    ///   attribution with the same ID overlaps `range`.
    pub fn add_attribution_with_options(
        &self,
        attribution: Attribution,
        range: Range<usize>,
        options: AddAttributionOptions,
    ) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        let spans = self
            .spans
            .add_attribution_with_options(attribution, range, options)?;
        Ok(self.with_same_text_and_placeholders(spans))
    }

    /// Returns a new [`AttributedText`] with `attribution` removed from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_attribution(
        &self,
        attribution: &Attribution,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        let spans = self.spans.remove_attribution(attribution, range)?;
        Ok(self.with_same_text_and_placeholders(spans))
    }

    /// Returns a new [`AttributedText`] with all attributions matching `id`
    /// removed from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_attributions_by_id(
        &self,
        id: &str,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        let spans = self.spans.remove_attributions_by_id(id, range)?;
        Ok(self.with_same_text_and_placeholders(spans))
    }

    /// Returns a new [`AttributedText`] with all attributions matching
    /// `predicate` removed from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_attributions_matching(
        &self,
        range: Range<usize>,
        predicate: impl FnMut(&Attribution) -> bool,
    ) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        let spans = self.spans.remove_attributions_matching(range, predicate)?;
        Ok(self.with_same_text_and_placeholders(spans))
    }

    /// Returns a new [`AttributedText`] with all attributions cleared within
    /// `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn clear_attributions(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        let spans = self.spans.clear_attributions(range)?;
        Ok(self.with_same_text_and_placeholders(spans))
    }

    /// Returns a new [`AttributedText`] with every attribution span removed,
    /// preserving the backing text and inline placeholders.
    pub fn clear_all_attributions(&self) -> Self {
        self.with_same_text_and_placeholders(AttributedSpans::new())
    }

    /// Returns a new [`AttributedText`] with the same backing text and inline
    /// placeholders, replacing its [`AttributedSpans`] with `spans`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] if any span exceeds the
    /// byte length of `self`, or [`AttributedTextError::InvalidUtf8Boundary`]
    /// if any span start or end does not lie on a UTF-8 character boundary.
    pub fn replace_attributions(
        &self,
        spans: AttributedSpans,
    ) -> Result<Self, AttributedTextError> {
        if self.spans.ptr_eq(&spans) {
            return Ok(self.clone());
        }
        let text = self.as_str_with_placeholders();
        for span in spans.iter() {
            validate_range_in_str(text, &span.range)?;
        }
        Ok(self.with_same_text_and_placeholders(spans))
    }

    /// Returns a new [`AttributedText`] with `attribution` toggled over `range`.
    ///
    /// If every byte in `range` already has `attribution`, removes it;
    /// otherwise adds it.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`],
    /// [`AttributedTextError::InvalidUtf8Boundary`], or
    /// [`AttributedTextError::ConflictingAttribution`].
    pub fn toggle_attribution(
        &self,
        attribution: Attribution,
        range: Range<usize>,
    ) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        let spans = self.spans.toggle_attribution(attribution, range)?;
        Ok(self.with_same_text_and_placeholders(spans))
    }

    // -----------------------------------------------------------------------
    // Structural text edits (preserving spans & placeholders)
    // -----------------------------------------------------------------------

    /// Returns a `&str` slice of [`Self::as_str_with_placeholders`] for `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn substring(&self, range: Range<usize>) -> Result<&str, AttributedTextError> {
        self.validate_range(&range)?;
        self.as_str_with_placeholders().get(range.clone()).ok_or(
            AttributedTextError::InvalidRange {
                range,
                len: Some(self.byte_len()),
            },
        )
    }

    /// Copies a sub-range of this [`AttributedText`], including its clipped and
    /// rebased spans and inline placeholders.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn copy_range(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        if range.start == range.end {
            return Ok(Self::empty());
        }
        if range.start == 0 && range.end == self.byte_len() {
            return Ok(self.clone());
        }

        let slice = self.substring(range.clone())?.to_owned();
        let spans = self.spans.copy_region(range.clone())?;
        let placeholders = self
            .placeholders()
            .range(range.clone())
            .filter(|&(&offset, _)| offset + PLACEHOLDER_UTF8_LEN <= range.end)
            .map(|(&offset, placeholder)| (offset - range.start, placeholder.clone()))
            .collect();
        Ok(Self::from_parts(slice, spans, placeholders))
    }

    /// Returns a new [`AttributedText`] with `other` appended to the end of
    /// `self`, coalescing compatible touching spans at the boundary.
    pub fn append(&self, other: &Self) -> Self {
        if other.is_empty() {
            return self.clone();
        }
        if self.is_empty() {
            return other.clone();
        }

        let offset = self.byte_len();
        let mut combined = String::with_capacity(offset + other.byte_len());
        combined.push_str(self.as_str_with_placeholders());
        combined.push_str(other.as_str_with_placeholders());

        let spans = self.spans.splice_into_gap(offset, &other.spans, true);

        let placeholders = if other.has_placeholders() {
            let mut merged = self.placeholders().clone();
            for (&p_offset, placeholder) in other.placeholders() {
                merged.insert(offset + p_offset, placeholder.clone());
            }
            Some(Arc::new(merged))
        } else {
            self.clone_placeholders()
        };

        Self {
            text_with_placeholders: Some(Arc::from(combined)),
            spans,
            placeholders,
        }
    }

    /// Returns a new [`AttributedText`] with plain `text` (carrying no
    /// attributions) appended to the end of `self`.
    pub fn append_str(&self, text: &str) -> Self {
        if text.is_empty() {
            return self.clone();
        }
        let existing = self.as_str_with_placeholders();
        let mut combined = String::with_capacity(existing.len() + text.len());
        combined.push_str(existing);
        combined.push_str(text);

        Self {
            text_with_placeholders: Some(Arc::from(combined)),
            spans: self.spans.clone(),
            placeholders: self.clone_placeholders(),
        }
    }

    /// Returns a new [`AttributedText`] with an inline [`Placeholder`]
    /// (carrying no attributions) appended to the end of `self`.
    pub fn append_placeholder(&self, placeholder: Placeholder) -> Self {
        let existing = self.as_str_with_placeholders();
        let offset = existing.len();
        let mut combined = String::with_capacity(offset + PLACEHOLDER_UTF8_LEN);
        combined.push_str(existing);
        combined.push(PLACEHOLDER_CHAR);

        let mut placeholders = self.placeholders().clone();
        placeholders.insert(offset, placeholder);

        Self {
            text_with_placeholders: Some(Arc::from(combined)),
            spans: self.spans.clone(),
            placeholders: Some(Arc::new(placeholders)),
        }
    }

    /// Returns a new [`AttributedText`] with `other` inserted at `byte_offset`,
    /// splitting any spans in `self` that cross `byte_offset` and merging
    /// compatible touching spans at the splice boundaries.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    pub fn insert(&self, byte_offset: usize, other: &Self) -> Result<Self, AttributedTextError> {
        self.validate_offset(byte_offset)?;
        if other.is_empty() {
            return Ok(self.clone());
        }
        if self.is_empty() {
            return Ok(other.clone());
        }
        if byte_offset == self.byte_len() {
            return Ok(self.append(other));
        }

        let delta = other.byte_len();
        let combined = splice_str(
            self.as_str_with_placeholders(),
            byte_offset..byte_offset,
            other.as_str_with_placeholders(),
        );
        let spans = self
            .spans
            .push_back_from(byte_offset, delta)
            .splice_into_gap(byte_offset, &other.spans, true);

        let placeholders = if self.has_placeholders() || other.has_placeholders() {
            let mut merged = shift_placeholders_map(self.placeholders(), byte_offset, delta);
            for (&p_offset, placeholder) in other.placeholders() {
                merged.insert(byte_offset + p_offset, placeholder.clone());
            }
            Some(Arc::new(merged))
        } else {
            None
        };

        Ok(Self {
            text_with_placeholders: Some(Arc::from(combined)),
            spans,
            placeholders,
        })
    }

    /// Returns a new [`AttributedText`] with plain `text` inserted at
    /// `byte_offset` and `apply_attributions` applied across the inserted range.
    ///
    /// Existing spans strictly crossing `byte_offset` are split around the
    /// insertion point; if a split span is compatible with one of
    /// `apply_attributions`, it merges seamlessly across the inserted text.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    /// - [`AttributedTextError::ConflictingAttribution`] if `apply_attributions`
    ///   itself contains two incompatible attributions with the same ID.
    pub fn insert_str(
        &self,
        byte_offset: usize,
        text: &str,
        apply_attributions: &[Attribution],
    ) -> Result<Self, AttributedTextError> {
        self.validate_offset(byte_offset)?;
        if text.is_empty() {
            return Ok(self.clone());
        }

        let inserted_spans = build_uniform_spans(text.len(), apply_attributions, byte_offset)?;
        let combined = splice_str(
            self.as_str_with_placeholders(),
            byte_offset..byte_offset,
            text,
        );
        let spans = self
            .spans
            .push_back_from(byte_offset, text.len())
            .splice_into_gap(byte_offset, &inserted_spans, true);
        let placeholders = self.shifted_placeholders_right(byte_offset, text.len());

        Ok(Self {
            text_with_placeholders: Some(Arc::from(combined)),
            spans,
            placeholders,
        })
    }

    /// Returns a new [`AttributedText`] with an inline [`Placeholder`] inserted
    /// at `byte_offset` and `apply_attributions` applied to the placeholder's
    /// byte range.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    /// - [`AttributedTextError::ConflictingAttribution`] if `apply_attributions`
    ///   itself contains two incompatible attributions with the same ID.
    pub fn insert_placeholder(
        &self,
        byte_offset: usize,
        placeholder: Placeholder,
        apply_attributions: &[Attribution],
    ) -> Result<Self, AttributedTextError> {
        self.validate_offset(byte_offset)?;
        let inserted_spans =
            build_uniform_spans(PLACEHOLDER_UTF8_LEN, apply_attributions, byte_offset)?;

        let mut placeholder_buf = [0u8; PLACEHOLDER_UTF8_LEN];
        let placeholder_str = PLACEHOLDER_CHAR.encode_utf8(&mut placeholder_buf);
        let combined = splice_str(
            self.as_str_with_placeholders(),
            byte_offset..byte_offset,
            placeholder_str,
        );
        let spans = self
            .spans
            .push_back_from(byte_offset, PLACEHOLDER_UTF8_LEN)
            .splice_into_gap(byte_offset, &inserted_spans, true);
        let mut placeholders =
            shift_placeholders_map(self.placeholders(), byte_offset, PLACEHOLDER_UTF8_LEN);
        placeholders.insert(byte_offset, placeholder);

        Ok(Self {
            text_with_placeholders: Some(Arc::from(combined)),
            spans,
            placeholders: Some(Arc::new(placeholders)),
        })
    }

    /// Returns a new [`AttributedText`] with `range` removed, contracting spans
    /// and removing/shifting inline placeholders accordingly.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_range(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        if range.start == range.end {
            return Ok(self.clone());
        }
        if range.start == 0 && range.end == self.byte_len() {
            return Ok(Self::empty());
        }

        let removed_len = range.end - range.start;
        let reduced = splice_str(self.as_str_with_placeholders(), range.clone(), "");
        let spans = self.spans.contract_range(range.clone())?;

        let placeholders = match self.placeholders.as_deref() {
            None => None,
            Some(existing)
                if existing
                    .last_key_value()
                    .is_none_or(|(&last, _)| last < range.start) =>
            {
                self.clone_placeholders()
            }
            Some(existing) => {
                let mut updated = BTreeMap::new();
                for (&offset, placeholder) in existing {
                    if offset < range.start {
                        updated.insert(offset, placeholder.clone());
                    } else if offset >= range.end {
                        updated.insert(offset - removed_len, placeholder.clone());
                    }
                }
                (!updated.is_empty()).then(|| Arc::new(updated))
            }
        };

        Ok(Self {
            text_with_placeholders: (!reduced.is_empty()).then(|| Arc::from(reduced)),
            spans,
            placeholders,
        })
    }

    /// Returns a new [`AttributedText`] with `range` replaced by `replacement`,
    /// updating spans and inline placeholders accordingly.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn replace_range(
        &self,
        range: Range<usize>,
        replacement: &Self,
    ) -> Result<Self, AttributedTextError> {
        self.validate_range(&range)?;
        if range.start == range.end {
            return self.insert(range.start, replacement);
        }
        if replacement.is_empty() {
            return self.remove_range(range);
        }
        if range.start == 0 && range.end == self.byte_len() {
            return Ok(replacement.clone());
        }

        let insert_at = range.start;
        self.remove_range(range)?.insert(insert_at, replacement)
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    fn validate_offset(&self, byte_offset: usize) -> Result<(), AttributedTextError> {
        let text = self.as_str_with_placeholders();
        let len = text.len();
        if byte_offset > len {
            return Err(AttributedTextError::OffsetOutOfBounds {
                offset: byte_offset,
                len,
            });
        }
        if !text.is_char_boundary(byte_offset) {
            return Err(AttributedTextError::InvalidUtf8Boundary {
                offset: byte_offset,
            });
        }
        Ok(())
    }

    fn validate_range(&self, range: &Range<usize>) -> Result<(), AttributedTextError> {
        validate_range_in_str(self.as_str_with_placeholders(), range)
    }

    fn shifted_placeholders_right(
        &self,
        from_offset: usize,
        delta: usize,
    ) -> Option<Arc<BTreeMap<usize, Placeholder>>> {
        if delta == 0 {
            return self.clone_placeholders();
        }
        let existing = self.placeholders.as_deref()?;
        if existing
            .last_key_value()
            .is_none_or(|(&last, _)| last < from_offset)
        {
            return self.clone_placeholders();
        }
        Some(Arc::new(shift_placeholders_map(
            existing,
            from_offset,
            delta,
        )))
    }
}

impl PartialEq for AttributedText {
    fn eq(&self, other: &Self) -> bool {
        let text_eq = match (&self.text_with_placeholders, &other.text_with_placeholders) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        if !text_eq || self.spans != other.spans {
            return false;
        }
        match (&self.placeholders, &other.placeholders) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        }
    }
}

impl Eq for AttributedText {}

impl fmt::Debug for AttributedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttributedText")
            .field("text_with_placeholders", &self.as_str_with_placeholders())
            .field("spans", &self.spans)
            .field("placeholders", self.placeholders())
            .finish()
    }
}

impl fmt::Display for AttributedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_plain_text())
    }
}

impl From<&str> for AttributedText {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for AttributedText {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

/// Fluent builder for constructing an [`AttributedText`] segment by segment.
///
/// Internally buffers mutations so multi-segment construction runs in linear
/// time before freezing into an immutable [`AttributedText`] on [`Self::build`].
///
/// # Example
///
/// ```
/// use attributed_text::{Attribution, AttributedText};
///
/// let bold = Attribution::named("bold");
/// let italics = Attribution::named("italics");
///
/// let text = AttributedText::builder()
///     .push_str("Hello, ")
///     .push_attributed("Super", [bold.clone()])?
///     .push_str(" ")
///     .push_attributed("Editor", [bold, italics])?
///     .push_str("!")
///     .build();
///
/// assert_eq!(text.to_plain_text(), "Hello, Super Editor!");
/// # Ok::<(), attributed_text::AttributedTextError>(())
/// ```
#[derive(Debug, Default, Clone)]
pub struct AttributedTextBuilder {
    text_with_placeholders: String,
    spans_by_id: BTreeMap<String, Vec<AttributionSpan>>,
    placeholders: BTreeMap<usize, Placeholder>,
}

impl AttributedTextBuilder {
    /// Creates an empty [`AttributedTextBuilder`].
    pub const fn new() -> Self {
        Self {
            text_with_placeholders: String::new(),
            spans_by_id: BTreeMap::new(),
            placeholders: BTreeMap::new(),
        }
    }

    /// Appends plain text with no attributions.
    #[must_use]
    pub fn push_str(mut self, text: &str) -> Self {
        self.text_with_placeholders.push_str(text);
        self
    }

    /// Appends text with the given attributions applied to the appended segment.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::ConflictingAttribution`] if `attributions`
    /// contains two incompatible attributions with the same ID.
    pub fn push_attributed(
        mut self,
        text: &str,
        attributions: impl IntoIterator<Item = Attribution>,
    ) -> Result<Self, AttributedTextError> {
        if text.is_empty() {
            return Ok(self);
        }
        let attributions: Vec<Attribution> = attributions.into_iter().collect();
        let offset = self.text_with_placeholders.len();
        let inserted_spans = build_uniform_spans(text.len(), &attributions, offset)?;
        self.text_with_placeholders.push_str(text);
        AttributedSpans::splice_into_vec_map(&mut self.spans_by_id, offset, &inserted_spans, true);
        Ok(self)
    }

    /// Appends an inline [`Placeholder`] with the given attributions applied to
    /// its byte range.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::ConflictingAttribution`] if `attributions`
    /// contains two incompatible attributions with the same ID.
    pub fn push_placeholder(
        mut self,
        placeholder: Placeholder,
        attributions: impl IntoIterator<Item = Attribution>,
    ) -> Result<Self, AttributedTextError> {
        let attributions: Vec<Attribution> = attributions.into_iter().collect();
        let offset = self.text_with_placeholders.len();
        let inserted_spans = build_uniform_spans(PLACEHOLDER_UTF8_LEN, &attributions, offset)?;
        self.text_with_placeholders.push(PLACEHOLDER_CHAR);
        AttributedSpans::splice_into_vec_map(&mut self.spans_by_id, offset, &inserted_spans, true);
        self.placeholders.insert(offset, placeholder);
        Ok(self)
    }

    /// Appends an existing [`AttributedText`] value.
    #[must_use]
    pub fn push_text(mut self, text: &AttributedText) -> Self {
        if text.is_empty() {
            return self;
        }
        let offset = self.text_with_placeholders.len();
        self.text_with_placeholders
            .push_str(text.as_str_with_placeholders());
        AttributedSpans::splice_into_vec_map(&mut self.spans_by_id, offset, text.spans(), true);
        for (&p_offset, placeholder) in text.placeholders() {
            self.placeholders
                .insert(offset + p_offset, placeholder.clone());
        }
        self
    }

    /// Consumes this builder and returns the finished immutable [`AttributedText`].
    pub fn build(self) -> AttributedText {
        AttributedText::from_parts(
            self.text_with_placeholders,
            AttributedSpans::from_vec_map(self.spans_by_id),
            self.placeholders,
        )
    }
}

/// Replaces `range` within `base` with `replacement`, returning a newly
/// allocated [`String`].
///
/// Precondition: `range` has already been validated against `base`.
fn splice_str(base: &str, range: Range<usize>, replacement: &str) -> String {
    let prefix = base.get(..range.start).unwrap_or("");
    let suffix = base.get(range.end..).unwrap_or("");
    let mut output = String::with_capacity(prefix.len() + replacement.len() + suffix.len());
    output.push_str(prefix);
    output.push_str(replacement);
    output.push_str(suffix);
    output
}

/// Returns a cloned placeholder map with all offsets `>= from_offset` shifted
/// right by `delta`.
fn shift_placeholders_map(
    existing: &BTreeMap<usize, Placeholder>,
    from_offset: usize,
    delta: usize,
) -> BTreeMap<usize, Placeholder> {
    existing
        .iter()
        .map(|(&offset, placeholder)| {
            let new_offset = if offset >= from_offset {
                offset + delta
            } else {
                offset
            };
            (new_offset, placeholder.clone())
        })
        .collect()
}

/// Validates that `range` is a valid, in-bounds UTF-8 range inside `text`.
fn validate_range_in_str(text: &str, range: &Range<usize>) -> Result<(), AttributedTextError> {
    let len = text.len();
    if range.start > range.end || range.end > len {
        return Err(AttributedTextError::InvalidRange {
            range: range.clone(),
            len: Some(len),
        });
    }
    if !text.is_char_boundary(range.start) {
        return Err(AttributedTextError::InvalidUtf8Boundary {
            offset: range.start,
        });
    }
    if !text.is_char_boundary(range.end) {
        return Err(AttributedTextError::InvalidUtf8Boundary { offset: range.end });
    }
    Ok(())
}

/// Builds an [`AttributedSpans`] covering `0..len` with all `attributions`,
/// translating any conflict range by `base_offset` so callers receive accurate
/// document-relative error offsets.
fn build_uniform_spans(
    len: usize,
    attributions: &[Attribution],
    base_offset: usize,
) -> Result<AttributedSpans, AttributedTextError> {
    let mut spans = AttributedSpans::new();
    for attribution in attributions {
        spans = spans
            .add_attribution(attribution.clone(), 0..len)
            .map_err(|err| match err {
                AttributedTextError::ConflictingAttribution {
                    existing,
                    new,
                    conflict_range,
                } => AttributedTextError::ConflictingAttribution {
                    existing,
                    new,
                    conflict_range: (conflict_range.start + base_offset)
                        ..(conflict_range.end + base_offset),
                },
                other => other,
            })?;
    }
    Ok(spans)
}
