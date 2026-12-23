//! Integration tests for [`Attribution`], [`AttributionData`],
//! [`NamedAttribution`], and [`Placeholder`].

use std::collections::HashSet;

use attributed_text::{Attribution, AttributionData, NamedAttribution, Placeholder};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LinkAttribution {
    url: String,
}

impl AttributionData for LinkAttribution {
    fn id(&self) -> &'static str {
        "link"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct NonMergeableTag {
    tag_id: u32,
}

impl AttributionData for NonMergeableTag {
    fn id(&self) -> &'static str {
        "tag"
    }

    fn can_merge_with(&self, _other: &Attribution) -> bool {
        false
    }
}

#[test]
fn named_attribution_equality_hashing_and_display() {
    let static_bold = NamedAttribution::from_static("bold");
    let owned_bold = NamedAttribution::new(String::from("bold"));
    let italics = NamedAttribution::from("italics");

    assert_eq!(static_bold, owned_bold);
    assert_ne!(static_bold, italics);
    assert_eq!(static_bold.name(), "bold");
    assert_eq!(static_bold.id(), "bold");
    assert_eq!(static_bold.to_string(), "[NamedAttribution: bold]");

    let a1 = Attribution::from(static_bold);
    let a2 = Attribution::named(String::from("bold"));
    let a3 = Attribution::named("italics");

    assert_eq!(a1, a2);
    assert_ne!(a1, a3);
    assert!(a1.can_merge_with(&a2));
    assert!(!a1.can_merge_with(&a3));

    let mut set = HashSet::new();
    set.insert(a1);
    assert!(set.contains(&a2));
    assert!(!set.contains(&a3));
}

#[test]
fn custom_attribution_downcast_and_merge_rules() {
    let link_a1 = Attribution::new(LinkAttribution {
        url: "https://a.example".to_owned(),
    });
    let link_a2 = Attribution::new(LinkAttribution {
        url: "https://a.example".to_owned(),
    });
    let link_b = Attribution::new(LinkAttribution {
        url: "https://b.example".to_owned(),
    });
    let named_link = Attribution::named("link");

    assert_eq!(link_a1.id(), "link");
    assert!(link_a1.is::<LinkAttribution>());
    assert!(!link_a1.is::<NamedAttribution>());
    assert_eq!(
        link_a1
            .downcast_ref::<LinkAttribution>()
            .map(|l| l.url.as_str()),
        Some("https://a.example")
    );
    assert_eq!(link_a1.downcast_ref::<NamedAttribution>(), None);

    assert_eq!(link_a1, link_a2);
    assert!(link_a1.can_merge_with(&link_a2));
    assert_ne!(link_a1, link_b);
    assert!(!link_a1.can_merge_with(&link_b));
    // Different concrete type with same ID does not compare equal or merge.
    assert_ne!(link_a1, named_link);
    assert!(!link_a1.can_merge_with(&named_link));
    assert!(!named_link.can_merge_with(&link_a1));
}

#[test]
fn custom_non_mergeable_attribution_never_merges() {
    let tag1 = Attribution::new(NonMergeableTag { tag_id: 7 });
    let tag2 = Attribution::new(NonMergeableTag { tag_id: 7 });

    assert_eq!(tag1, tag2);
    assert!(!tag1.can_merge_with(&tag2));
}

#[test]
fn placeholder_downcast_and_equality() {
    #[derive(Debug, PartialEq, Eq)]
    struct InlineImage {
        id: u64,
    }

    #[derive(Debug, PartialEq, Eq)]
    struct MentionChip {
        id: u64,
    }

    let img_a = Placeholder::new(InlineImage { id: 1 });
    let img_a_dup = Placeholder::new(InlineImage { id: 1 });
    let img_b = Placeholder::new(InlineImage { id: 2 });
    let mention = Placeholder::new(MentionChip { id: 1 });

    assert!(img_a.is::<InlineImage>());
    assert!(!img_a.is::<MentionChip>());
    assert_eq!(
        img_a.downcast_ref::<InlineImage>(),
        Some(&InlineImage { id: 1 })
    );
    assert_eq!(img_a.downcast_ref::<MentionChip>(), None);

    assert_eq!(img_a, img_a_dup);
    assert_ne!(img_a, img_b);
    assert_ne!(img_a, mention);
}
