# `attributed_text`

Rendering-agnostic text paired with arbitrary semantic metadata spans and inline placeholders—built in pure Rust for rich document editors.

Part of [`super_editor_rs`](https://github.com/matthew-carroll/super_editor_rs), bringing the [Super Editor](https://github.com/superlistapp/super_editor) architecture to native Rust across macOS, iOS, visionOS, Android, Windows, and Linux.

## Why `attributed_text`?

Most UI toolkits couple rich text to visual rendering structures (`NSAttributedString`, Android `Spannable`, Flutter `TextSpan`, HTML DOMs). That coupling breaks down quickly when building a serious editor:

- Formatting rules, links, comments, mentions, spellcheck highlights, and custom domain annotations shouldn't depend on a UI framework or text-shaping engine.
- Editor logic, serialization, collaborative sync, and unit tests should run cleanly without initializing a GUI toolkit.
- Translating semantic attributions into styled runs for any renderer should be a clean, one-way projection.

`attributed_text` separates **what text means** from **how text is drawn**.

## Features

- **Immutable with structural sharing** — Both `AttributedText` and `AttributedSpans` are immutable value types backed by `Arc` structural sharing: every edit returns a new value while sharing unchanged text, spans, and placeholders, and cloning is $O(1)$.
- **Zero dependencies & `#![forbid(unsafe_code)]`** — Pure `std` Rust that compiles anywhere (desktop, mobile, FFI, Wasm).
- **Extensible typed attributions** — Attach simple `NamedAttribution`s (`"bold"`, `"italics"`) or arbitrary custom structs implementing `AttributionData` (hyperlinks, comment thread IDs, colors, mentions) with customizable merge rules.
- **Guaranteed-valid, half-open spans** — Every range uses standard exclusive-end `Range<usize>` (`start..end`). Spans with different IDs overlap freely; spans with the same ID are stored sorted and non-overlapping with conflict detection (or opt-in overwrite).
- **Inline non-text placeholders** — Embed arbitrary `Placeholder` payloads (inline images, mention chips, math widgets) anchored to `'\u{FFFC}'` (`PLACEHOLDER_CHAR`), with zero-copy plain-text extraction when no placeholders are present.
- **Structural text editing** — `insert`, `insert_str`, `insert_placeholder`, `remove_range`, `replace_range`, `copy_range`, and `append` return new values with all spans and placeholders synchronized automatically.
- **Native IME & platform coordinate helpers** — Canonical UTF-8 byte offsets with validated conversions to and from UTF-16 code units (Apple `NSRange`, Android, Win32/DirectWrite) and Unicode scalar (`char`) indices.
- **Renderer-ready projections** — Collapse overlapping spans into contiguous `MultiAttributionSpan` runs or iterate ordered `AttributionEvent` / `SpanMarker` boundaries.

## Installation

Once published to crates.io:

```toml
[dependencies]
attributed_text = "0.1"
```

While developing inside the `super_editor_rs` workspace:

```toml
[dependencies]
attributed_text = { path = "../attributed_text" }
```

## Quick Start

```rust
use attributed_text::{Attribution, AttributedText};

fn main() -> Result<(), attributed_text::AttributedTextError> {
    let bold = Attribution::named("bold");
    let italics = Attribution::named("italics");

    let text = AttributedText::new("Hello, Super Editor!")
        .add_attribution(bold.clone(), 7..19)?
        .add_attribution(italics.clone(), 13..19)?;

    // Collapse overlapping attributions into contiguous styled runs for rendering.
    for run in text.collapse_spans() {
        let slice = text.substring(run.range)?;
        println!("{slice:?} -> {:?}", run.attributions);
    }
    // "Hello, " -> []
    // "Super "  -> [NamedAttribution { name: "bold" }]
    // "Editor"  -> [NamedAttribution { name: "bold" }, NamedAttribution { name: "italics" }]
    // "!"       -> []

    Ok(())
}
```

You can also assemble rich text fluently with `AttributedText::builder()`:

```rust
use attributed_text::{Attribution, AttributedText};

let bold = Attribution::named("bold");
let italics = Attribution::named("italics");

let text = AttributedText::builder()
    .push_str("Hello, ")
    .push_attributed("Super", [bold.clone()])?
    .push_str(" ")
    .push_attributed("Editor", [bold, italics])?
    .push_str("!")
    .build();

assert_eq!(text.to_plain_text(), "Hello, Super Editor!");
```

## Custom Attributions

Implement `AttributionData` on any `Debug + Eq + Hash + Send + Sync + 'static` type. Attributions with different `id()` values overlap freely; attributions sharing an `id()` are mutually exclusive unless `can_merge_with` returns `true` (by default, equal values of the same concrete type merge).

```rust
use attributed_text::{AddAttributionOptions, Attribution, AttributionData, AttributedText};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct LinkAttribution {
    url: String,
}

impl AttributionData for LinkAttribution {
    fn id(&self) -> &'static str {
        "link"
    }
}

let link_a = Attribution::new(LinkAttribution {
    url: "https://example.com".to_owned(),
});
let link_b = Attribution::new(LinkAttribution {
    url: "https://rust-lang.org".to_owned(),
});

let text = AttributedText::new("Visit Rust today").add_attribution(link_a, 6..10)?;

// Conflicting same-ID attributions fail without modifying `text`...
assert!(text.add_attribution(link_b.clone(), 6..10).is_err());

// ...or can explicitly overwrite existing conflicting spans, returning a new value:
let updated = text.add_attribution_with_options(link_b, 6..10, AddAttributionOptions::overwrite())?;

let active = updated.attributions_at(6);
let link = active[0].downcast_ref::<LinkAttribution>();
assert_eq!(link.map(|l| l.url.as_str()), Some("https://rust-lang.org"));
```

## Inline Placeholders

Placeholders reserve a single Unicode Object Replacement Character (`'\u{FFFC}'`, 3 UTF-8 bytes / 1 `char` / 1 UTF-16 code unit) inside the backing string so text offsets, attributions, and IME positions stay aligned:

```rust
use attributed_text::{Attribution, AttributedText, Placeholder, TextElement};

#[derive(Debug, PartialEq, Eq)]
struct MentionChip {
    handle: String,
}

let mention = Placeholder::new(MentionChip {
    handle: "@matt".to_owned(),
});

let text = AttributedText::builder()
    .push_str("Hello ")
    .push_placeholder(mention.clone(), [Attribution::named("bold")])?
    .push_str("!")
    .build();

assert_eq!(text.to_plain_text(), "Hello !");
assert_eq!(text.to_plain_text_with_replacement("[@matt]"), "Hello [@matt]!");
assert_eq!(text.element_at(6)?, TextElement::Placeholder(&mention));
```

## Indexing & Coordinate Conversions

All indices and ranges in `attributed_text` are **UTF-8 byte offsets** using **half-open `Range<usize>` (`start..end`)** semantics—consistent with Rust strings and slices.

When bridging to platform IMEs or text engines that index by UTF-16 code units or Unicode scalar values, use the built-in validated converters:

- `utf8_to_utf16` / `utf16_to_utf8` and `utf8_range_to_utf16` / `utf16_range_to_utf8`
- `utf8_to_char` / `char_to_utf8` and `utf8_range_to_char` / `char_range_to_utf8`

Invalid UTF-8 boundaries, mid-surrogate UTF-16 offsets, and out-of-bounds indices return explicit `AttributedTextError` variants rather than panicking.

## Changelog

See [CHANGELOG.md](./CHANGELOG.md) for release history and notable changes.

## License

Licensed under the MIT License — see [LICENSE](../../LICENSE).
