# Packaged dependencies

This private Rust build does not ship Microsoft Visual C++ runtime DLLs. The
Rust MSVC targets are linked with the static C runtime, and the package contains
only the product executables, documentation, installation scripts and the
package metadata.

Windows, Media Foundation, Direct3D 11, Direct2D, DirectWrite, Windows Imaging
Component and DXGI are operating-system components, not bundled codecs. No
original video wallpapers or media samples are packaged. The UI screenshots
depict only the product interface with no wallpaper content.

Rust crates linked by the product are listed with their Cargo metadata licenses
in RUST_THIRD_PARTY_NOTICES.md. Those components retain their own terms.

The license of the project is in the file LICENSE. It does not cover the parts
named here, nor the parts of an earlier app that are used with permission.

The emoji names in the search bar are based on the emoji list of [rich](https://github.com/Textualize/rich), copyright (c) 2020 Will McGugan, used under the MIT licence. The order, the symbols and most search words are our own.

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
