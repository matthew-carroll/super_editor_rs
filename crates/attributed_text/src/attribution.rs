//! Semantic attribution traits and handles.
//!
//! An [`Attribution`] represents a rendering-agnostic piece of metadata applied
//! to a span of text (such as bold, italics, a hyperlink with a URL, a comment
//! thread ID, or any application-defined struct).
//!
//! Attributions with **different IDs** can freely overlap (e.g., `"bold"` and
//! `"italics"`). Attributions with the **same ID** cannot overlap unless they
//! are mergeable via [`AttributionData::can_merge_with`].

use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Trait implemented by custom attribution payload types.
///
/// Any `Debug + Eq + Hash + Send + Sync + 'static` type can implement
/// [`AttributionData`] and be stored inside an [`Attribution`] handle.
///
/// # Example
///
/// ```
/// use attributed_text::{Attribution, AttributionData};
///
/// #[derive(Debug, Clone, PartialEq, Eq, Hash)]
/// struct LinkAttribution {
///     url: String,
/// }
///
/// impl AttributionData for LinkAttribution {
///     fn id(&self) -> &'static str {
///         "link"
///     }
/// }
///
/// let link = Attribution::new(LinkAttribution {
///     url: "https://example.com".to_owned(),
/// });
/// assert_eq!(link.id(), "link");
/// assert_eq!(
///     link.downcast_ref::<LinkAttribution>().map(|l| l.url.as_str()),
///     Some("https://example.com"),
/// );
/// ```
pub trait AttributionData: fmt::Debug + Eq + Hash + Send + Sync + Sized + 'static {
    /// Identifier grouping mutually exclusive attributions.
    ///
    /// Attributions with different IDs may overlap freely. Attributions with
    /// the same ID cannot overlap unless [`Self::can_merge_with`] returns `true`.
    fn id(&self) -> &str;

    /// Returns `true` if `self` can be merged with `other` into a single
    /// contiguous span.
    ///
    /// The default implementation returns `true` when `other` holds the same
    /// concrete type and compares equal to `self`.
    fn can_merge_with(&self, other: &Attribution) -> bool {
        other.downcast_ref::<Self>() == Some(self)
    }
}

/// Object-safe internal trait bridging [`AttributionData`] into [`Attribution`].
trait DynAttribution: fmt::Debug + Send + Sync + 'static {
    fn id(&self) -> &str;
    fn can_merge_with(&self, other: &Attribution) -> bool;
    fn as_any(&self) -> &dyn Any;
    fn dyn_eq(&self, other: &dyn DynAttribution) -> bool;
    fn dyn_hash(&self, state: &mut dyn Hasher);
}

impl<T: AttributionData> DynAttribution for T {
    fn id(&self) -> &str {
        AttributionData::id(self)
    }

    fn can_merge_with(&self, other: &Attribution) -> bool {
        AttributionData::can_merge_with(self, other)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn dyn_eq(&self, other: &dyn DynAttribution) -> bool {
        other.as_any().downcast_ref::<Self>() == Some(self)
    }

    fn dyn_hash(&self, mut state: &mut dyn Hasher) {
        TypeId::of::<Self>().hash(&mut state);
        self.hash(&mut state);
    }
}

/// A cheaply cloneable, type-erased attribution handle.
///
/// [`Attribution`] can wrap either a simple [`NamedAttribution`] (via
/// [`Attribution::named`]) or any custom type implementing [`AttributionData`]
/// (via [`Attribution::new`] or [`From`]).
#[derive(Clone)]
pub struct Attribution {
    inner: Arc<dyn DynAttribution>,
}

impl Attribution {
    /// Wraps a custom [`AttributionData`] value in an [`Attribution`] handle.
    pub fn new<T: AttributionData>(data: T) -> Self {
        Self {
            inner: Arc::new(data),
        }
    }

    /// Creates a [`NamedAttribution`] wrapped in an [`Attribution`] handle.
    pub fn named(name: impl Into<Cow<'static, str>>) -> Self {
        Self::new(NamedAttribution::new(name))
    }

    /// Returns this attribution's ID.
    pub fn id(&self) -> &str {
        self.inner.id()
    }

    /// Returns `true` if `self` and `other` can merge into one larger span.
    pub fn can_merge_with(&self, other: &Self) -> bool {
        self.inner.can_merge_with(other)
    }

    /// Returns `true` if the underlying concrete value has type `T`.
    pub fn is<T: AttributionData>(&self) -> bool {
        self.inner.as_any().is::<T>()
    }

    /// Attempts to borrow the underlying concrete value as `&T`.
    pub fn downcast_ref<T: AttributionData>(&self) -> Option<&T> {
        self.inner.as_any().downcast_ref::<T>()
    }
}

impl<T: AttributionData> From<T> for Attribution {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl PartialEq for Attribution {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner) || self.inner.dyn_eq(&*other.inner)
    }
}

impl Eq for Attribution {}

impl Hash for Attribution {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.inner.dyn_hash(state);
    }
}

impl fmt::Debug for Attribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.fmt(f)
    }
}

/// A simple attribution identified purely by a string name (e.g., `"bold"`, `"italics"`).
///
/// Two [`NamedAttribution`] values with the same name compare equal and can
/// merge into a single contiguous span.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NamedAttribution {
    name: Cow<'static, str>,
}

impl NamedAttribution {
    /// Creates a [`NamedAttribution`] from a static string slice or owned [`String`].
    pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
        Self { name: name.into() }
    }

    /// Creates a [`NamedAttribution`] from a `'static` string slice without allocating.
    pub const fn from_static(name: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
        }
    }

    /// Returns the attribution name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl AttributionData for NamedAttribution {
    fn id(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for NamedAttribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[NamedAttribution: {}]", self.name)
    }
}

impl From<&'static str> for NamedAttribution {
    fn from(value: &'static str) -> Self {
        Self::from_static(value)
    }
}

impl From<String> for NamedAttribution {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}
