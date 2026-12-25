//! Rendering-agnostic, immutable text paired with arbitrary semantic metadata
//! spans and inline placeholders.
//!
//! `attributed_text` models rich text independently of any UI framework or
//! text-shaping engine. Applications attach semantic [`Attribution`] values
//! (formatting flags, links, comments, mentions, custom domain structs) and
//! inline [`Placeholder`] objects to UTF-8 text, then query, collapse, edit,
//! and translate offsets for native platform APIs.
//!
//! Both [`AttributedText`] and [`AttributedSpans`] are **immutable** value
//! types backed by reference-counted structural sharing: every transformation
//! leaves the original value unchanged and returns a new value, while cloning
//! is $O(1)$.
//!
//! # Core types
//!
//! - [`AttributedText`] — Immutable UTF-8 text combined with
//!   [`AttributedSpans`] and inline [`Placeholder`]s, plus value-returning
//!   structural edits (`insert`, `remove_range`, `replace_range`, `copy_range`,
//!   `append`) and UTF-8 ↔ UTF-16 ↔ `char` offset conversions.
//! - [`AttributedSpans`] — Immutable, sorted, non-overlapping per-ID span
//!   collection with conflict detection, collapsing ([`MultiAttributionSpan`]),
//!   and boundary events ([`AttributionEvent`], [`SpanMarker`]).
//! - [`Attribution`] / [`AttributionData`] / [`NamedAttribution`] — Extensible
//!   type-erased attribution handles supporting custom payloads and merge rules.
//! - [`Placeholder`] — Type-erased inline non-text content occupying a single
//!   [`PLACEHOLDER_CHAR`] (`'\u{FFFC}'`) slot.
//!
//! # Example
//!
//! ```
//! use attributed_text::{Attribution, AttributedText};
//!
//! let bold = Attribution::named("bold");
//! let italics = Attribution::named("italics");
//!
//! let text = AttributedText::new("Hello, Super Editor!")
//!     .add_attribution(bold.clone(), 7..19)?
//!     .add_attribution(italics.clone(), 13..19)?;
//!
//! let runs = text.collapse_spans();
//! assert_eq!(runs.len(), 4);
//! assert_eq!(text.substring(runs[0].range.clone())?, "Hello, ");
//! assert!(runs[0].attributions.is_empty());
//! assert_eq!(text.substring(runs[1].range.clone())?, "Super ");
//! assert_eq!(runs[1].attributions, vec![bold.clone()]);
//! assert_eq!(text.substring(runs[2].range.clone())?, "Editor");
//! assert_eq!(runs[2].attributions, vec![bold, italics]);
//! assert_eq!(text.substring(runs[3].range.clone())?, "!");
//! assert!(runs[3].attributions.is_empty());
//! # Ok::<(), attributed_text::AttributedTextError>(())
//! ```

#![forbid(unsafe_code)]

mod attribution;
mod error;
mod placeholder;
mod spans;
mod text;

pub use crate::attribution::{Attribution, AttributionData, NamedAttribution};
pub use crate::error::AttributedTextError;
pub use crate::placeholder::{PLACEHOLDER_CHAR, PLACEHOLDER_UTF8_LEN, Placeholder};
pub use crate::spans::{
    AddAttributionOptions, AttributedSpans, AttributionEvent, AttributionSpan,
    MultiAttributionSpan, SpanMarker, SpanMarkerType,
};
pub use crate::text::{AttributedText, AttributedTextBuilder, TextElement};
