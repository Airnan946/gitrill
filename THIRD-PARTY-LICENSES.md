# GitRill third-party licenses and notices

GitRill's own code and assets are licensed under the [Apache License 2.0](LICENSE-APACHE). See [NOTICE](NOTICE) for attribution. The upstream terms below apply separately to third-party components.

[LICENSE-THIRD-PARTY.txt](LICENSE-THIRD-PARTY.txt) lists the external packages resolved from `Cargo.lock` across targets, including build and test dependencies. It groups identical notices and license texts. The packages linked into a particular executable vary by target and features.

## Direct Cargo dependencies

Versions come from the locked workspace. Each package link points to the corresponding release.

| Package | Declared license | Role |
| --- | --- | --- |
| [cpui](https://docs.rs/crate/cpui/0.4.3) and [cpui-desktop](https://docs.rs/crate/cpui-desktop/0.4.3) 0.4.3 | Apache-2.0 | UI and desktop integration |
| [cpui-render 0.4.3](https://docs.rs/crate/cpui-render/0.4.3) | Apache-2.0 | PNG metadata and pixel-limited decoding |
| [image-webp 0.2.5](https://docs.rs/crate/image-webp/0.2.5) | MIT OR Apache-2.0 | WebP dimensions before decoding |
| [zune-jpeg 0.5.19](https://docs.rs/crate/zune-jpeg/0.5.19) | MIT OR Apache-2.0 OR Zlib | JPEG dimensions before decoding |
| [miniz_oxide 0.9.1](https://docs.rs/crate/miniz_oxide/0.9.1) | MIT OR Zlib OR Apache-2.0 | Compression of sealed history cache blocks |
| [similar 2.7.0](https://docs.rs/crate/similar/2.7.0) | Apache-2.0 | Line and word differences |
| [syntect 5.3.0](https://docs.rs/crate/syntect/5.3.0) | MIT | Syntax highlighting, with separate grammar notices below |
| [notify 8.2.2](https://docs.rs/crate/notify/8.2.2) | CC0-1.0 | Repository watchers |
| [serde 1.0.230](https://docs.rs/crate/serde/1.0.230) and [serde_json 1.0.157](https://docs.rs/crate/serde_json/1.0.157) | MIT OR Apache-2.0 | Preferences |
| [shlex 2.0.1](https://docs.rs/crate/shlex/2.0.1) | MIT OR Apache-2.0 | Clone arguments |
| [tempfile 3.27.0](https://docs.rs/crate/tempfile/3.27.0) | MIT OR Apache-2.0 | Temporary files and repositories |
| [unicode-segmentation 1.14.0](https://docs.rs/crate/unicode-segmentation/1.14.0) | MIT OR Apache-2.0 | Grapheme boundaries |
| [libc 0.2.192](https://docs.rs/crate/libc/0.2.192) | MIT OR Apache-2.0 | Unix process control and local time conversion |
| [objc2-app-kit](https://docs.rs/crate/objc2-app-kit/0.2.2) and [objc2-foundation](https://docs.rs/crate/objc2-foundation/0.2.2) 0.2.2 | MIT | macOS window integration |
| [windows-sys 0.61.2](https://docs.rs/crate/windows-sys/0.61.2) | MIT OR Apache-2.0 | Windows process and window APIs |
| [find-msvc-tools 0.1.18](https://docs.rs/crate/find-msvc-tools/0.1.18) | MIT OR Apache-2.0 | Build only, Windows resource compilation |
| [cpui-test 0.4.3](https://docs.rs/crate/cpui-test/0.4.3) | Apache-2.0 AND OFL-1.1 | Tests only, including Inter and Geist Mono fonts |
| [ureq 3.6.1](https://docs.rs/crate/ureq/3.6.1) | MIT OR Apache-2.0 | Streaming update downloads |
| [rustls 0.23.49](https://docs.rs/crate/rustls/0.23.49) | Apache-2.0 OR ISC OR MIT | HTTPS transport |
| [ring 0.17.14](https://docs.rs/crate/ring/0.17.14) | Apache-2.0 AND ISC | TLS provider, Ed25519, SHA-256 and random tokens |
| [base64 0.22.1](https://docs.rs/crate/base64/0.22.1) | MIT OR Apache-2.0 | Signed envelope decoding |
| [zip 4.6.1](https://docs.rs/crate/zip/4.6.1) | MIT | Windows and macOS update archives |
| [tar 0.4.47](https://docs.rs/crate/tar/0.4.47) and [flate2 1.2.0](https://docs.rs/crate/flate2/1.2.0) | MIT OR Apache-2.0 | Linux update archives |

## References and assets

- [SourceGit v2026.26](https://github.com/sourcegit-org/sourcegit/tree/50d7101d) informed GitRill's features, color palettes, file watching and repository scanning. Specific references include the [file state and conflict model](https://github.com/sourcegit-org/sourcegit/blob/50d7101d/src/Models/Change.cs), [status, branch and stash queries](https://github.com/sourcegit-org/sourcegit/tree/50d7101d/src/Commands), [repository ownership checks](https://github.com/sourcegit-org/sourcegit/blob/50d7101d/src/Models/SafeDirectories.cs) and [Git editor callbacks](https://github.com/sourcegit-org/sourcegit/blob/50d7101d/src/App.axaml.cs). The [SourceGit MIT license](https://github.com/sourcegit-org/sourcegit/blob/50d7101d/LICENSE) is reproduced in the copyright entry and shared MIT text below.
- [Winc](https://github.com/DEEIX-AI/Winc/tree/7b79c1c) (GPL-3.0-or-later) is a design and engineering reference. GitRill does not directly import Winc code or assets. The Apache-2.0 CPUI distribution separately credits Winc as the origin of its renderer. The upstream CPUI notices are reproduced in `LICENSE-THIRD-PARTY.txt` under `cpui 0.4.3 / NOTICE` and `cpui-test 0.4.3 / NOTICE`.
- GitRill's branch mark (`logo.png`, macOS and Windows icons) is rendered by `scripts/icon.swift`. The welcome illustration (`folder@2x.png`) was created for GitRill. In-app control icons are provided through CPUI.
- GitRill invokes the user's installed Git CLI. The desktop packaging scripts do not bundle Git or Git LFS.

## Embedded data and platform-specific notices

**Syntax definitions.** GitRill loads syntect's default newline-aware syntax set. The [syntect 5.3.0 source](https://github.com/trishume/syntect/tree/e4670846ecf16d8832db6c43d531bec466214e27/testdata) pins [Sublime Text Packages](https://github.com/sublimehq/Packages/tree/fa6b8629c95041bf262d4c1dab95c456a0530122). The [default terms](https://github.com/sublimehq/Packages/blob/fa6b8629c95041bf262d4c1dab95c456a0530122/LICENSE) apply unless a file carries its own terms or an accompanying license. The C#, YAML and Rust notices are listed below.

```text
Permission to copy, use, modify, sell and distribute this
software is granted. This software is provided "as is" without
express or implied warranty, and with no claim as to its
suitability for any purpose.
```

**Packaging tools.** The Windows installer uses [NSIS](https://nsis.sourceforge.io/License) with its default zlib compression. The Linux AppImage includes the [Type 2 runtime 20251108](https://github.com/AppImage/type2-runtime/tree/20251108). Its license and embedded library references are included in `usr/share/doc/gitrill/LICENSE-AppImage-runtime` inside the image. The runtime and its build scripts are available at the linked revision.

**Linux.** The Wayland backend of `winit` uses the [KWin blur bindings](https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/linux/wayland/types/kwin_blur.rs). The Rust crate `wayland-protocols-plasma` declares MIT. Its [blur.xml](https://docs.rs/crate/wayland-protocols-plasma/0.3.12/source/plasma-wayland-protocols/src/protocols/blur.xml) carries LGPL-2.1-or-later. The inventory includes the protocol notices and `COPYING.LIB`. Review the actual generated bindings and distribution requirements for each Linux release.

## Additional MIT notices

The following attributions share the MIT permission and warranty text below. Some Cargo archives omit a standalone license file.

- SourceGit — Copyright (c) 2026 sourcegit
- [objc2 family](https://github.com/madsmtm/objc2/blob/e282618be4c3a3b9542957e0c8540e9588472ce8/LICENSE.txt) — Copyright (c) Steven Sheldon. See also the [newer upstream licensing notes](https://github.com/madsmtm/objc2/blob/7b1abfd750a2cacaea71d6a56ecfb83cb7de560b/LICENSE.md) on individual crates and Apple SDKs.
- [dispatch 0.2.0](https://github.com/SSheldon/rust-dispatch/blob/82d6c7a5b75dc0c71c3f46f87bb6c16a476f7748/Cargo.toml) — Steven Sheldon
- [xim-ctext and xim-parser](https://github.com/Riey/xim-rs/blob/65f77e44524ba487285a63aac4080faf2c05b4ed/LICENSE) — Copyright (c) 2020 Riey
- [C# grammar](https://github.com/sublimehq/Packages/blob/fa6b8629c95041bf262d4c1dab95c456a0530122/C%23/C%23.sublime-syntax) — Copyright (c) 2016 Sublime Text HQ Pty, @gwenzek, Matthew Winter @wintermi, Adam Lickel @lickel
- [YAML grammar](https://github.com/sublimehq/Packages/blob/fa6b8629c95041bf262d4c1dab95c456a0530122/YAML/YAML.sublime-syntax) — Copyright (c) 2015 FichteFoll <fichtefoll2@googlemail.com>
- [Rust grammar](https://github.com/sublimehq/Packages/blob/fa6b8629c95041bf262d4c1dab95c456a0530122/Rust/LICENSE.txt)

```text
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
```

## Maintaining the notices

After dependency changes, run `python3 scripts/licenses.py` and review the diff against the direct dependencies, nested assets and upstream notices above. Run `python3 scripts/licenses.py --check` to detect a stale generated file. This check compares files only. It cannot determine which components a particular build ships or resolve terms for new assets.

Desktop distributions include `LICENSE-APACHE`, `NOTICE`, `THIRD-PARTY-LICENSES.md` and `LICENSE-THIRD-PARTY.txt`. The macOS and Linux packaging scripts and the Windows GNU build script check the archived files against the workspace. For native Windows builds, run `python -B scripts/package.py windows target/release/gitrill.exe --installer` with NSIS 3 after building. To verify an existing archive from the same source tree, run `python -B scripts/package.py verify <macos|linux|windows> <archive>`.
