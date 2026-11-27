# ADR 0019: Skia renderer for text quality

- Status: Accepted
- Date: 2026-11-27

## Context

Interface text looked softer and thinner than in other applications,
especially on 1x (non-Retina) displays. Slint's default features on the
desktop enable only the FemtoVG renderer (plus the software renderer).
FemtoVG rasterizes glyphs itself into a texture atlas: no hinting, no
platform font smoothing, and no gamma-correct text blending. Native
applications draw text with the OS rasterizer (CoreText on macOS,
DirectWrite on Windows, FreeType on Linux).

## Decision

Enable Slint's `renderer-skia` feature in the `cherry-git` (app) crate.
With Skia compiled in, Slint's winit backend picks it first (Metal on macOS,
Direct3D on Windows, OpenGL or Vulkan on Linux). Skia draws glyphs through
the platform font rasterizer, so stems have the same weight and edges the
same crispness as native text. FemtoVG stays compiled in (default
features) and is used if Skia cannot create a surface. The renderer can be
forced for comparison with `SLINT_BACKEND=winit-skia` or
`SLINT_BACKEND=winit-femtovg`.

The feature is enabled only in the app crate: the GUI tests use the
headless testing backend and do not need Skia.

## Alternatives considered

- **Keep FemtoVG and tune fonts or sizes.** Does not fix the rasterization;
  text stays unhinted and light.
- **Software renderer.** Also rasterizes glyphs itself, and renders on the
  CPU.
- **Patch Slint** to change FemtoVG's text pipeline. Large, fork to
  maintain.

## Consequences

- `skia-bindings` downloads prebuilt Skia binaries from GitHub on the first
  build (macOS x86_64/arm64, Windows MSVC, Linux x86_64 GNU). Offline builds
  need the binaries cached or `SKIA_BINARIES_URL` pointing at a local copy;
  targets without prebuilt binaries build Skia from source (needs Python 3,
  Ninja, and clang), which is slow.
- First build is several minutes longer; the release binary grows by
  several megabytes.
- Linux builds need the fontconfig and FreeType development packages, which
  CI and the README already install.
