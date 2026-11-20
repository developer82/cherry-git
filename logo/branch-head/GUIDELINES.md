# Cherry Git — Logo Guidelines (Branch Head)

## 1. The logo
**Idea:** a git-branch icon whose branch bends down into a cherry stem. Two commits sit on the main line, the branch leaves the top commit, and the commit you picked is the cherry.

| Version | File | Use |
|---|---|---|
| Horizontal (primary) | `final/cherry-git-horizontal.svg` | Website header, README, docs |
| Stacked | `final/cherry-git-stacked.svg` | Splash screens, stickers, square spaces |
| Symbol | `final/cherry-git-symbol.svg` | When the name is already nearby |
| Symbol, small cut | `final/cherry-git-symbol-small.svg` (+ `-ink`, `-reversed`) | Anything **below 48 px** (heavier strokes, bigger holes and fruit) |
| Wordmark | `final/cherry-git-wordmark.svg` (+ `-black`, `-reversed`) | Rare: only where the symbol is shown separately |
| App icon | `final/cherry-git-app-icon.svg` / `-dark.svg` | macOS/iOS/desktop icons |
| Reversed | `*-reversed.svg`, `*-on-dark.svg` | On Ink or dark UI (geometry thinned for light-on-dark) |
| One colour | `*-black.svg`, `*-ink.svg`, `*-white.svg` | Single-colour print, embossing, embroidery |
| Web icons | `final/web/` | favicon.ico/svg, PNG icons, `site.webmanifest`, `head-snippet.html` |
| PNGs | `final/png/` | Slides and docs where SVG isn't supported |

Every master file is built from geometry by `../src/build_branch_head.py`, using the shared helpers and wordmark in `../src/build_logo.py`. They are all filled outlines, with no live text and no strokes. **Edit the script and re-run it instead of editing the SVGs by hand.**

## 2. Clear space
Leave space equal to **one commit-ring diameter (D)** on every side. D is about 17 % of the symbol's height. The space grows and shrinks with the logo.

## 3. Minimum size
| Version | Screen | Print |
|---|---|---|
| Horizontal | 120 px wide | 30 mm wide |
| Stacked | 72 px wide | 18 mm wide |
| Symbol | 16 px (use the small cut below 48 px) | 5 mm |

At 16 px the holes in the commit rings close up and they read as dots. That's expected; the branch and the cherry still read.

## 4. Colour
| Name | HEX | RGB | CMYK (approx.) | Pantone (closest, verify) |
|---|---|---|---|---|
| Cherry | `#D0213D` | 208 33 61 | 0 95 75 10 | 199 C |
| Ink | `#1F1A1C` | 31 26 28 | 60 65 55 85 | Black 7 C |
| Paper | `#FBF7F4` | 251 247 244 | 0 1 2 1 | — |

- **Only the cherry is red** (plus the dot on the i). The branch, the commits, the leaf and the letters are always Ink, or Paper when reversed.
- Contrast: Cherry on white 5.3:1 · Cherry on Paper 5.0:1 · Cherry on Ink 3.2:1 (fine for graphics; don't use it for small text on Ink) · Ink on Paper 16:1.
- **Approved pairs:** full colour on white or Paper · reversed on Ink · all-Ink or all-black on light backgrounds · all-white on Cherry or photos.
- Never put the full-colour logo on Cherry red, because the cherry disappears.

## 5. Typography
- The wordmark is custom lettering, set in lowercase **cherry git**. It's a rounded monoline drawn with the same stroke ends as the branch, and the dot on the i is a tiny red cherry. No font licence is needed.
- Product UI and marketing type: suggested pairing is a neutral grotesk (Inter or the system UI font) for text, plus JetBrains Mono for code. Both are open-licensed.
- **Never type "cherry git" in a font as a stand-in for the wordmark.**

## 6. Don'ts
- Don't stretch, rotate, mirror or skew the logo. Mirrored, the branch reads backwards.
- Don't add extra commits or branches to the symbol. Patterns built from the graph are fine, but keep them separate from the logo.
- Don't colour the commits or the leaf red.
- Don't add shadows, gradients or outlines.
- Don't rearrange or resize the parts of a lockup.
- Don't use the regular symbol below 48 px; use the small cut.
- Don't place the logo on a busy background without a solid backing.

## 7. Handover notes
- **Tests run:** SVG audit (all masters 98–100/100: one colour set, no live text, no strokes, no rasters); rendered and checked at 16/32/64 px, on dark, in one colour, as an app icon, and in mockups (README, terminal, site, sticker, social).
- **Known risk:** the rounded top can read as a lowercase "n" or "h". The open commit rings and the cherry carry the meaning; keep them visible.
- **Open items:**
  - Trademark clearance hasn't been done. Run a professional search, especially in class 9 (software). The mark sits close to common git-branch icons (for example GitHub's octicon), so a reverse-image check matters here.
  - Print colours (CMYK and Pantone) are estimates. Check them against a physical swatch book before print runs.
  - There are no PDF/EPS masters. Export them from the SVGs if a printer asks.
- **Presentation:** `presentation.html` (slides as PNGs in `slides/`).
