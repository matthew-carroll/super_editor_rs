//! Inline non-text placeholders embedded inside [`crate::AttributedText`].
//!
//! Placeholders represent non-text inline content—such as inline images,
//! mention chips, or math widgets—that occupy a single character position
//! (`'\u{FFFC}'`, Unicode Object Replacement Character) within the text.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// Unicode Object Replacement Character (`U+FFFC`) used to reserve a single
/// character slot for each inline [`Placeholder`].
pub const PLACEHOLDER_CHAR: char = '\u{FFFC}';

/// UTF-8 byte length of [`PLACEHOLDER_CHAR`] (`3` bytes).
pub const PLACEHOLDER_UTF8_LEN: usize = PLACEHOLDER_CHAR.len_utf8();

/// Internal object-safe trait for type-erased placeholder payloads.
trait DynPlaceholder: fmt::Debug + Send + Sync + 'static {
    fn as_any(&self) -> &dyn Any;
    fn dyn_eq(&self, other: &dyn DynPlaceholder) -> bool;
}

impl<T: fmt::Debug + Eq + Send + Sync + 'static> DynPlaceholder for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn dyn_eq(&self, other: &dyn DynPlaceholder) -> bool {
        other.as_any().downcast_ref::<Self>() == Some(self)
    }
}

/// A cheaply cloneable, type-erased inline placeholder payload.
///
/// Any `Debug + Eq + Send + Sync + 'static` type can be wrapped with
/// [`Placeholder::new`] and later inspected via [`Placeholder::downcast_ref`].
///
/// # Example
///
/// ```
/// use attributed_text::Placeholder;
///
/// #[derive(Debug, PartialEq, Eq)]
/// struct InlineImage {
///     asset_id: String,
/// }
///
/// let placeholder = Placeholder::new(InlineImage {
///     asset_id: "hero.png".to_owned(),
/// });
/// assert!(placeholder.is::<InlineImage>());
/// assert_eq!(
///     placeholder.downcast_ref::<InlineImage>().map(|img| img.asset_id.as_str()),
///     Some("hero.png"),
/// );
/// ```
#[derive(Clone)]
pub struct Placeholder {
    inner: Arc<dyn DynPlaceholder>,
}

impl Placeholder {
    /// Wraps any `Debug + Eq + Send + Sync + 'static` value in a [`Placeholder`].
    pub fn new<T: fmt::Debug + Eq + Send + Sync + 'static>(value: T) -> Self {
        Self {
            inner: Arc::new(value),
        }
    }

    /// Returns `true` if the underlying concrete value has type `T`.
    pub fn is<T: fmt::Debug + Eq + Send + Sync + 'static>(&self) -> bool {
        self.inner.as_any().is::<T>()
    }

    /// Attempts to borrow the underlying concrete value as `&T`.
    pub fn downcast_ref<T: fmt::Debug + Eq + Send + Sync + 'static>(&self) -> Option<&T> {
        self.inner.as_any().downcast_ref::<T>()
    }
}

impl PartialEq for Placeholder {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner) || self.inner.dyn_eq(&*other.inner)
    }
}

impl Eq for Placeholder {}

impl fmt::Debug for Placeholder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.fmt(f)
    }
}
