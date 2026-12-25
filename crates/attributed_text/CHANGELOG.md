# Changelog

All notable changes to `attributed_text` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **`AttributedText`** — Pure-Rust, `#![forbid(unsafe_code)]`, zero-dependency, immutable `Arc`-backed representation of UTF-8 text paired with semantic metadata spans and inline placeholders.
- **Extensible attributions (`Attribution`, `AttributionData`, `NamedAttribution`)** — Cheaply cloneable, `Arc`-backed type-erased attribution handles supporting custom `Debug + Eq + Hash + Send + Sync + 'static` payloads, downcasting (`is`, `downcast_ref`), and customizable span merge rules (`can_merge_with`).
- **Immutable span storage & operations (`AttributedSpans`, `AttributionSpan`, `AddAttributionOptions`)** — Per-ID sorted, non-overlapping half-open (`Range<usize>`) span storage with structural sharing, conflict detection, optional `auto_merge` and `overwrite_conflicting`, value-returning add/remove/clear/toggle operations, and structural span transforms (`push_back`, `push_back_from`, `expand_at`, `contract_range`, `copy_region`).
- **Renderer-ready projections (`MultiAttributionSpan`, `AttributionEvent`, `SpanMarker`, `SpanMarkerType`)** — Sweep-line `collapse_spans`, grouped boundary events (`attribution_events`), and ordered start/end markers (`markers`).
- **Inline placeholders (`Placeholder`, `TextElement`, `PLACEHOLDER_CHAR`, `PLACEHOLDER_UTF8_LEN`)** — Type-erased non-text inline payloads anchored to `U+FFFC` with zero-copy `to_plain_text()` when no placeholders are present and `to_plain_text_with_replacement()`.
- **Immutable structural text edits & fluent builder (`AttributedTextBuilder`)** — Value-returning `copy_range`, `substring`, `replace_attributions`, `append`, `append_str`, `append_placeholder`, `insert`, `insert_str`, `insert_placeholder`, `remove_range`, and `replace_range` keeping spans and placeholders in sync while sharing unmodified data.
- **Coordinate conversions** — Validated UTF-8 ↔ UTF-16 ↔ `char` offset and range conversion helpers (`utf8_to_utf16`, `utf16_to_utf8`, `utf8_to_char`, `char_to_utf8`, and range equivalents) for native platform IME integration.
- **Explicit error handling (`AttributedTextError`)** — Fallible `Result`-based validation for out-of-bounds offsets, invalid ranges, misaligned UTF-8 boundaries, mid-surrogate UTF-16 offsets, invalid `char` offsets, and attribution conflicts.

[Unreleased]: https://github.com/matthew-carroll/super_editor_rs/commits/main
