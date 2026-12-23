//! [`AttributedText`], inline element views, coordinate conversions, and builder API.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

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

/// Plain UTF-8 text paired with semantic [`AttributedSpans`] and optional
/// inline [`Placeholder`] objects.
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
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AttributedText {
    text_with_placeholders: String,
    spans: AttributedSpans,
    placeholders: BTreeMap<usize, Placeholder>,
}

impl AttributedText {
    /// Creates an empty [`AttributedText`].
    pub const fn empty() -> Self {
        Self {
            text_with_placeholders: String::new(),
            spans: AttributedSpans::new(),
            placeholders: BTreeMap::new(),
        }
    }

    /// Creates a new [`AttributedText`] containing plain text with no
    /// attributions or placeholders.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text_with_placeholders: text.into(),
            spans: AttributedSpans::new(),
            placeholders: BTreeMap::new(),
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
            text_with_placeholders: text,
            spans,
            placeholders: BTreeMap::new(),
        })
    }

    /// Returns an [`AttributedTextBuilder`] for fluently assembling rich text
    /// and inline placeholders.
    pub const fn builder() -> AttributedTextBuilder {
        AttributedTextBuilder::new()
    }

    /// Returns the raw backing UTF-8 string, including a [`PLACEHOLDER_CHAR`]
    /// (`'\u{FFFC}'`) at every inline placeholder position.
    pub const fn as_str_with_placeholders(&self) -> &str {
        self.text_with_placeholders.as_str()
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
        if self.placeholders.is_empty() {
            return Cow::Borrowed(self.text_with_placeholders.as_str());
        }

        let mut output = String::with_capacity(self.text_with_placeholders.len());
        let mut cursor = 0;
        for &offset in self.placeholders.keys() {
            if let Some(chunk) = self.text_with_placeholders.get(cursor..offset) {
                output.push_str(chunk);
            }
            output.push_str(replacement);
            cursor = offset + PLACEHOLDER_UTF8_LEN;
        }
        if let Some(tail) = self.text_with_placeholders.get(cursor..) {
            output.push_str(tail);
        }
        Cow::Owned(output)
    }

    /// Returns the UTF-8 byte length of [`Self::as_str_with_placeholders`].
    pub const fn byte_len(&self) -> usize {
        self.text_with_placeholders.len()
    }

    /// Returns the number of Unicode scalar values (`char`s), counting each
    /// placeholder as `1`.
    pub fn char_len(&self) -> usize {
        self.text_with_placeholders.chars().count()
    }

    /// Returns the number of UTF-16 code units, counting each placeholder as
    /// `1` and each non-BMP scalar (such as emoji) as `2`.
    pub fn utf16_len(&self) -> usize {
        self.text_with_placeholders.encode_utf16().count()
    }

    /// Returns `true` if the text contains no characters or placeholders.
    pub const fn is_empty(&self) -> bool {
        self.text_with_placeholders.is_empty()
    }

    /// Returns a read-only reference to the underlying [`AttributedSpans`].
    pub const fn spans(&self) -> &AttributedSpans {
        &self.spans
    }

    /// Returns all inline placeholders keyed by their UTF-8 byte offset.
    pub const fn placeholders(&self) -> &BTreeMap<usize, Placeholder> {
        &self.placeholders
    }

    /// Returns `true` if this text contains at least one inline placeholder.
    pub fn has_placeholders(&self) -> bool {
        !self.placeholders.is_empty()
    }

    /// Returns the inline [`Placeholder`] at `byte_offset`, if one exists there.
    pub fn placeholder_at(&self, byte_offset: usize) -> Option<&Placeholder> {
        self.placeholders.get(&byte_offset)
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
        let len = self.byte_len();
        if byte_offset >= len {
            return Err(AttributedTextError::OffsetOutOfBounds {
                offset: byte_offset,
                len,
            });
        }
        if !self.text_with_placeholders.is_char_boundary(byte_offset) {
            return Err(AttributedTextError::InvalidUtf8Boundary {
                offset: byte_offset,
            });
        }
        if let Some(placeholder) = self.placeholders.get(&byte_offset) {
            return Ok(TextElement::Placeholder(placeholder));
        }
        self.text_with_placeholders
            .get(byte_offset..)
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
        let prefix = self.text_with_placeholders.get(..byte_offset).ok_or(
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
        for (byte_idx, ch) in self.text_with_placeholders.char_indices() {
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
        let prefix = self.text_with_placeholders.get(..byte_offset).ok_or(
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
        for (byte_idx, _) in self.text_with_placeholders.char_indices() {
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
    // Attribution mutations
    // -----------------------------------------------------------------------

    /// Applies `attribution` over `range` using default [`AddAttributionOptions`].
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
        &mut self,
        attribution: Attribution,
        range: Range<usize>,
    ) -> Result<(), AttributedTextError> {
        self.add_attribution_with_options(attribution, range, AddAttributionOptions::default())
    }

    /// Applies `attribution` over `range` with custom [`AddAttributionOptions`].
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
        &mut self,
        attribution: Attribution,
        range: Range<usize>,
        options: AddAttributionOptions,
    ) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        self.spans
            .add_attribution_with_options(attribution, range, options)
    }

    /// Removes `attribution` from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_attribution(
        &mut self,
        attribution: &Attribution,
        range: Range<usize>,
    ) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        self.spans.remove_attribution(attribution, range)
    }

    /// Removes all attributions with the given `id` from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_attributions_by_id(
        &mut self,
        id: &str,
        range: Range<usize>,
    ) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        self.spans.remove_attributions_by_id(id, range)
    }

    /// Removes all attributions matching `predicate` from `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_attributions_matching(
        &mut self,
        range: Range<usize>,
        predicate: impl FnMut(&Attribution) -> bool,
    ) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        self.spans.remove_attributions_matching(range, predicate)
    }

    /// Clears all attributions within `range`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn clear_attributions(&mut self, range: Range<usize>) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        self.spans.clear_attributions(range)
    }

    /// Removes every attribution span from this text.
    pub fn clear_all_attributions(&mut self) {
        self.spans.clear_all();
    }

    /// Toggles `attribution` over `range`.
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
        &mut self,
        attribution: Attribution,
        range: Range<usize>,
    ) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        self.spans.toggle_attribution(attribution, range)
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
        self.text_with_placeholders
            .get(range.clone())
            .ok_or(AttributedTextError::InvalidRange {
                range,
                len: Some(self.byte_len()),
            })
    }

    /// Copies a sub-range of this [`AttributedText`], including its clipped and
    /// rebased spans and inline placeholders.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn copy_range(&self, range: Range<usize>) -> Result<Self, AttributedTextError> {
        let slice = self.substring(range.clone())?.to_owned();
        let spans = self.spans.copy_region(range.clone())?;
        let placeholders = self
            .placeholders
            .range(range.clone())
            .filter(|&(&offset, _)| offset + PLACEHOLDER_UTF8_LEN <= range.end)
            .map(|(&offset, placeholder)| (offset - range.start, placeholder.clone()))
            .collect();
        Ok(Self {
            text_with_placeholders: slice,
            spans,
            placeholders,
        })
    }

    /// Appends another [`AttributedText`] to the end of `self`, coalescing
    /// compatible touching spans at the boundary.
    pub fn append(&mut self, other: &Self) {
        if other.is_empty() {
            return;
        }
        let offset = self.byte_len();
        self.text_with_placeholders
            .push_str(&other.text_with_placeholders);
        self.spans.splice_into_gap(offset, &other.spans, true);
        for (&p_offset, placeholder) in &other.placeholders {
            self.placeholders
                .insert(offset + p_offset, placeholder.clone());
        }
    }

    /// Appends plain text with no attributions to the end of `self`.
    pub fn append_str(&mut self, text: &str) {
        self.text_with_placeholders.push_str(text);
    }

    /// Appends an inline [`Placeholder`] with no attributions to the end of `self`.
    pub fn append_placeholder(&mut self, placeholder: Placeholder) {
        let offset = self.byte_len();
        self.text_with_placeholders.push(PLACEHOLDER_CHAR);
        self.placeholders.insert(offset, placeholder);
    }

    /// Inserts `other` at `byte_offset`, splitting any spans in `self` that
    /// cross `byte_offset` and merging compatible touching spans at the splice
    /// boundaries.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    pub fn insert(&mut self, byte_offset: usize, other: &Self) -> Result<(), AttributedTextError> {
        self.validate_offset(byte_offset)?;
        if other.is_empty() {
            return Ok(());
        }

        let delta = other.byte_len();
        self.text_with_placeholders
            .insert_str(byte_offset, &other.text_with_placeholders);
        self.spans.push_back_from(byte_offset, delta);
        self.spans.splice_into_gap(byte_offset, &other.spans, true);
        self.shift_placeholders_right(byte_offset, delta);
        for (&p_offset, placeholder) in &other.placeholders {
            self.placeholders
                .insert(byte_offset + p_offset, placeholder.clone());
        }
        Ok(())
    }

    /// Inserts plain `text` at `byte_offset` and applies `apply_attributions`
    /// across the inserted range.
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
        &mut self,
        byte_offset: usize,
        text: &str,
        apply_attributions: &[Attribution],
    ) -> Result<(), AttributedTextError> {
        self.validate_offset(byte_offset)?;
        if text.is_empty() {
            return Ok(());
        }

        let inserted_spans = build_uniform_spans(text.len(), apply_attributions, byte_offset)?;
        self.text_with_placeholders.insert_str(byte_offset, text);
        self.spans.push_back_from(byte_offset, text.len());
        self.spans
            .splice_into_gap(byte_offset, &inserted_spans, true);
        self.shift_placeholders_right(byte_offset, text.len());
        Ok(())
    }

    /// Inserts an inline [`Placeholder`] at `byte_offset` and applies
    /// `apply_attributions` to the placeholder's byte range.
    ///
    /// # Errors
    ///
    /// - [`AttributedTextError::OffsetOutOfBounds`] if `byte_offset > self.byte_len()`.
    /// - [`AttributedTextError::InvalidUtf8Boundary`] if `byte_offset` is not
    ///   on a UTF-8 character boundary.
    /// - [`AttributedTextError::ConflictingAttribution`] if `apply_attributions`
    ///   itself contains two incompatible attributions with the same ID.
    pub fn insert_placeholder(
        &mut self,
        byte_offset: usize,
        placeholder: Placeholder,
        apply_attributions: &[Attribution],
    ) -> Result<(), AttributedTextError> {
        self.validate_offset(byte_offset)?;
        let inserted_spans =
            build_uniform_spans(PLACEHOLDER_UTF8_LEN, apply_attributions, byte_offset)?;

        let mut placeholder_buf = [0u8; PLACEHOLDER_UTF8_LEN];
        let placeholder_str = PLACEHOLDER_CHAR.encode_utf8(&mut placeholder_buf);
        self.text_with_placeholders
            .insert_str(byte_offset, placeholder_str);
        self.spans.push_back_from(byte_offset, PLACEHOLDER_UTF8_LEN);
        self.spans
            .splice_into_gap(byte_offset, &inserted_spans, true);
        self.shift_placeholders_right(byte_offset, PLACEHOLDER_UTF8_LEN);
        self.placeholders.insert(byte_offset, placeholder);
        Ok(())
    }

    /// Removes `range` from this text, contracting spans and removing/shifting
    /// inline placeholders accordingly.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn remove_range(&mut self, range: Range<usize>) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        if range.start == range.end {
            return Ok(());
        }

        let removed_len = range.end - range.start;
        self.text_with_placeholders.replace_range(range.clone(), "");
        self.spans.contract_range(range.clone())?;

        let existing = std::mem::take(&mut self.placeholders);
        for (offset, placeholder) in existing {
            if offset < range.start {
                self.placeholders.insert(offset, placeholder);
            } else if offset >= range.end {
                self.placeholders.insert(offset - removed_len, placeholder);
            }
        }
        Ok(())
    }

    /// Replaces `range` with `replacement`, updating spans and inline
    /// placeholders atomically.
    ///
    /// # Errors
    ///
    /// Returns [`AttributedTextError::InvalidRange`] or
    /// [`AttributedTextError::InvalidUtf8Boundary`] if `range` is invalid.
    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        replacement: &Self,
    ) -> Result<(), AttributedTextError> {
        self.validate_range(&range)?;
        let insert_at = range.start;
        self.remove_range(range)?;
        self.insert(insert_at, replacement)
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    fn validate_offset(&self, byte_offset: usize) -> Result<(), AttributedTextError> {
        let len = self.byte_len();
        if byte_offset > len {
            return Err(AttributedTextError::OffsetOutOfBounds {
                offset: byte_offset,
                len,
            });
        }
        if !self.text_with_placeholders.is_char_boundary(byte_offset) {
            return Err(AttributedTextError::InvalidUtf8Boundary {
                offset: byte_offset,
            });
        }
        Ok(())
    }

    fn validate_range(&self, range: &Range<usize>) -> Result<(), AttributedTextError> {
        validate_range_in_str(&self.text_with_placeholders, range)
    }

    fn shift_placeholders_right(&mut self, from_offset: usize, delta: usize) {
        if delta == 0 || self.placeholders.is_empty() {
            return;
        }
        let shifted: Vec<(usize, Placeholder)> = self
            .placeholders
            .split_off(&from_offset)
            .into_iter()
            .map(|(offset, placeholder)| (offset + delta, placeholder))
            .collect();
        self.placeholders.extend(shifted);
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
    text: AttributedText,
}

impl AttributedTextBuilder {
    /// Creates an empty [`AttributedTextBuilder`].
    pub const fn new() -> Self {
        Self {
            text: AttributedText::empty(),
        }
    }

    /// Appends plain text with no attributions.
    #[must_use]
    pub fn push_str(mut self, text: &str) -> Self {
        self.text.append_str(text);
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
        let attributions: Vec<Attribution> = attributions.into_iter().collect();
        let offset = self.text.byte_len();
        self.text.insert_str(offset, text, &attributions)?;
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
        let offset = self.text.byte_len();
        self.text
            .insert_placeholder(offset, placeholder, &attributions)?;
        Ok(self)
    }

    /// Appends an existing [`AttributedText`] value.
    #[must_use]
    pub fn push_text(mut self, text: &AttributedText) -> Self {
        self.text.append(text);
        self
    }

    /// Consumes this builder and returns the finished [`AttributedText`].
    pub fn build(self) -> AttributedText {
        self.text
    }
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
        spans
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
