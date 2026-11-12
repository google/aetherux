# Audio Timeline Scrubber (`d2c_12`)

- **Viewport**: `400x280dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 200 220
capture step_1.png
tap 320 220
capture holdout.png
```

## Measured Mock Calibration (`400x280dp` @ `1.50x` density, `600x420px`)

- **Frame**: `400x280dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#090D16`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 280] | VStack pad 28/18/38/18 gaps 21.3,14 align stretch
  G1 group [18.7, 28, 362.7, 14.7] width fill | HStack gap 128 align start justify space-between
    T1 text [18.7, 28, 180, 14.7] TS3 17sp w700 #F8FAFC
    T2 text [326.7, 28.7, 54.7, 12.7] TS4 16sp w700 #38BDF8
  S1 surface [18, 64, 364, 112] fill #1E293B radius 12.5 width fill | VStack pad 34/16/29.3/16 gap 16 align start
    G2 group [34, 98, 255.3, 10.7] | HStack gap 5.3 align stretch
      T3 text [34, 98, 129.3, 10.7] TS2 12.5sp w500? #94A3B8
      T4 text [168.7, 98.7, 120.7, 9.3] TS2 12.5sp w500? #94A3B8
    G3 group [34, 124.7, 332, 22] width fill | ZStack (overlap) align mixed
      S2 surface [34, 124.7, 63.3, 22] fill #06B6D4 radii 11/9.5/9.5/11
      S3 surface [90.7, 124.7, 275.3, 22] fill #0F172A radii 0/11/11/0
  G4 group [18, 190, 364, 52] width fill | HStack gap 10.7 align stretch
    S4 surface [18, 190, 114, 52] fill #0284C7 radius 10.3 | single child pad 21.3/25.3/20/26.7 align-x center align-y center
      T5 text [44.7, 211.3, 62, 10.7] TS5 13sp w700 #FFFFFF align center
    S5 surface [143.3, 190, 114, 52] fill #1E293B radius 10.3 | single child pad 21.3/24/20/24 align-x center align-y center
      T6 text [166.7, 211.3, 67.3, 10.7] TS1 14sp w700 #FFFFFF align center
    S6 surface [268, 190, 114, 52] fill #1E293B radius 10.3 | single child pad 20/18.7/20/20 align-x center align-y center
      T7 text [287.3, 210.7, 76, 11.3] TS1 14sp w700 #FFFFFF align center
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T6, T7)
  - `TS2`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T3, T4)
  - `TS3`: `fontSize: 17`, `fontWeight: 700` (used by T1)
  - `TS4`: `fontSize: 16`, `fontWeight: 700` (used by T2)
  - `TS5`: `fontSize: 13`, `fontWeight: 700` (used by T5)
- **Palette** (role: color):
  - `C1` canvas: `#090D16`
  - `C2` surface-1: `#1E293B`
  - `C3` surface-2: `#0F172A`
  - `C4` accent: `#0284C7`
  - `C5` accent: `#06B6D4`
  - `C6` text-primary: `#F8FAFC`
  - `C7` text-secondary: `#94A3B8`
  - `C8` accent: `#38BDF8`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`400x280dp`), changed region `[18, 28.7, 340, 213.3]`
    - S2 surface disappeared `#06B6D4` at `[34, 124.7, 63.3, 22]`
    - new surface appeared `#06B6D4` at `[34, 124.7, 183.3, 22]`
    - new text appeared `#06B6D4` at `[208, 124.7, 10, 22]`
    - S3 surface resized `275.33x22` → `155.33x22` at `[210.7, 124.7, 155.3, 22]`
    - S4 surface fill `#0284C7` → `#1E293B` at `[18, 190, 114, 52]`
    - S5 surface fill `#1E293B` → `#0284C7` at `[143.3, 190, 114, 52]`
- **Ambiguities** (decide explicitly):
  - `A1`: children of G3 overlap; use a ZStack / absolute positioning or verify grouping
  - `A2`: S4 looks like a button or chip (rounded surface with one text label)
  - `A3`: S5 looks like a button or chip (rounded surface with one text label)
  - `A4`: S6 looks like a button or chip (rounded surface with one text label)

