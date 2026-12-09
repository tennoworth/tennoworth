# Third-party notices

Release builds write `THIRD-PARTY-NOTICES.txt` here with
`bun scripts/third-party-notices.ts` before bundling it, so every installed
copy carries the licence texts of the Rust crates, native libraries and OCR
model it ships. The file is generated, not committed: it depends on the
platform's bundled libraries. A local `cargo tauri build` without it bundles
this README alone.
