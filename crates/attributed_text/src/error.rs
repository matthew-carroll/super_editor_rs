//! Error types returned by [`crate::AttributedText`] and [`crate::AttributedSpans`] operations.

use std::fmt;
use std::ops::Range;

use crate::Attribution;

/// Errors that can occur when querying or modifying attributed text and spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributedTextError {
    /// A byte range was invalid (`start > end`) or exceeded the text length.
    InvalidRange {
        /// The invalid byte range that was provided.
        range: Range<usize>,
        /// The total UTF-8 byte length of the text (when validated against text).
        len: Option<usize>,
    },
    /// A byte offset exceeded the valid bounds of the text.
    OffsetOutOfBounds {
        /// The out-of-bounds byte offset.
        offset: usize,
        /// The total UTF-8 byte length of the text (including placeholder characters).
        len: usize,
    },
    /// A byte offset did not fall on a UTF-8 character boundary.
    InvalidUtf8Boundary {
        /// The misaligned byte offset.
        offset: usize,
    },
    /// A UTF-16 code-unit offset was out of bounds or fell inside a surrogate pair.
    InvalidUtf16Offset {
        /// The invalid UTF-16 code-unit offset.
        offset: usize,
        /// The total UTF-16 code-unit length of the text.
        utf16_len: usize,
    },
    /// A Unicode scalar (`char`) offset was out of bounds.
    InvalidCharOffset {
        /// The invalid `char` offset.
        offset: usize,
        /// The total `char` count of the text.
        char_len: usize,
    },
    /// Adding an attribution conflicted with an existing overlapping attribution of the same ID.
    ConflictingAttribution {
        /// The existing attribution that conflicted.
        existing: Attribution,
        /// The new attribution being added.
        new: Attribution,
        /// The overlapping byte range where the conflict occurred.
        conflict_range: Range<usize>,
    },
}

impl fmt::Display for AttributedTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRange {
                range,
                len: Some(len),
            } => {
                write!(
                    f,
                    "invalid byte range {}..{} for text of byte length {len}",
                    range.start, range.end
                )
            }
            Self::InvalidRange { range, len: None } => {
                write!(f, "invalid byte range {}..{}", range.start, range.end)
            }
            Self::OffsetOutOfBounds { offset, len } => {
                write!(
                    f,
                    "byte offset {offset} is out of bounds for text of byte length {len}"
                )
            }
            Self::InvalidUtf8Boundary { offset } => {
                write!(
                    f,
                    "byte offset {offset} is not on a UTF-8 character boundary"
                )
            }
            Self::InvalidUtf16Offset { offset, utf16_len } => {
                write!(
                    f,
                    "invalid UTF-16 offset {offset} for text of UTF-16 length {utf16_len}"
                )
            }
            Self::InvalidCharOffset { offset, char_len } => {
                write!(
                    f,
                    "character offset {offset} is out of bounds for text of character length {char_len}"
                )
            }
            Self::ConflictingAttribution {
                existing,
                new,
                conflict_range,
            } => {
                write!(
                    f,
                    "cannot add attribution {new:?} over conflicting attribution {existing:?} in range {}..{}",
                    conflict_range.start, conflict_range.end
                )
            }
        }
    }
}

impl std::error::Error for AttributedTextError {}
