# FlatMark

A lightweight, fully self-contained offline markdown reader for Windows.

Single executable, zero runtime dependencies, no internet required.

## Features

- Renders Markdown with full CommonMark support
- Syntax-highlighted code blocks
- LaTeX-to-Unicode math symbol conversion
- Clickable table of contents sidebar
- Drag-and-drop or open files via dialog
- Embedded math font (STIX Two Math) for broad Unicode coverage
- Dark theme

## Download

Grab the latest `.exe` from [Releases](../../releases). No installation needed — just run it.

Verify your download with the `.sha256` checksum file included in each release.

## Build from source

Requires [Rust](https://rustup.rs/) and the MSVC toolchain (Visual Studio Build Tools).

```
git clone https://github.com/YOUR_USERNAME/flatmark.git
cd flatmark
cargo build --release
```

The binary will be at `target/release/flatmark.exe`.

## License

[MIT](LICENSE)

The bundled [STIX Two Math](https://github.com/stipub/stixfonts) font is licensed under the [SIL Open Font License 1.1](fonts/OFL.txt).
