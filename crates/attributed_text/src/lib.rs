//! Rendering-agnostic text with arbitrary metadata spans.
//!
//! `attributed_text` encodes semantic metadata (formatting, links, mentions,
//! inline placeholders, custom annotations, etc.) over plain text independently
//! of any UI toolkit or text-shaping engine.

#![forbid(unsafe_code)]

/// Plain text paired with arbitrary metadata spans.
///
/// This is an initial scaffold type; attribution spans, placeholders, and
/// UTF-8 / UTF-16 indexing helpers will be designed and implemented next.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AttributedText {
    text: String,
}

impl AttributedText {
    /// Creates a new [`AttributedText`] containing the given plain text with no attributions.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    /// Returns the underlying plain text as a string slice.
    pub const fn as_str(&self) -> &str {
        self.text.as_str()
    }

    /// Returns the byte length of the underlying UTF-8 text.
    pub const fn byte_len(&self) -> usize {
        self.text.len()
    }

    /// Returns `true` if the underlying text contains no bytes.
    pub const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::AttributedText;

    #[test]
    fn creates_empty_attributed_text() {
        let text = AttributedText::default();
        assert!(text.is_empty());
        assert_eq!(text.byte_len(), 0);
        assert_eq!(text.as_str(), "");
    }

    #[test]
    fn stores_plain_text() {
        let text = AttributedText::new("Hello, Super Editor!");
        assert!(!text.is_empty());
        assert_eq!(text.as_str(), "Hello, Super Editor!");
    }
}
