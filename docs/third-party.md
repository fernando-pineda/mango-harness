# Third-party material

Fonts, icons and design work by others that this repository contains. Cargo and npm packages carry
their own license files and are not listed here. A packaged app must ship this file and the font
license, because MIT and the OFL ask for their notices in every copy.

| Material | Where | License |
|---|---|---|
| BoardUI free components, tokens and type scale, ported to Rust and SwiftUI | `apps/desktop/src/theme/board.rs`, `apps/desktop/src/ui/`, `apps/ios/HarnessKit/Sources/HarnessPresentation/BoardSpec.swift`, `apps/ios/MangoHarness/Design/BoardUI/` | MIT, notice below |
| BoardUI Pro components, ported to Rust | none yet | [BoardUI license](https://www.boardui.com/license), see below |
| Geist and Geist Mono 1.10.0 | `apps/desktop/assets/fonts/`, `apps/ios/MangoHarness/Fonts/` | SIL OFL 1.1, `apps/desktop/assets/fonts/Geist-OFL.txt` and `apps/ios/MangoHarness/Fonts/OFL.txt` |
| Remix Icon 4.9.1 | `apps/desktop/src/ui/icons.rs` | [Remix Icon License 1.0](https://github.com/Remix-Design/RemixIcon/blob/master/License) |

## BoardUI Pro

The Pro license allows modified source inside an end product and in private repositories. It forbids
publishing the source and shipping it as a UI kit. So this repository stays private, and it holds
only the Rust and SwiftUI ports: never BoardUI's own TSX or CSS, and never the license key.

## Remix Icon

This project uses icons from Remix Icon (https://remixicon.com), licensed under the Remix Icon
License v1.0. They may be used and modified as part of a product. They may not be sold as an icon set,
nor used as a logo, an app icon or a brand mark.

## BoardUI free source

MIT License

Copyright (c) 2026 Mertcan Dundar Esmergul (BoardUI)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
