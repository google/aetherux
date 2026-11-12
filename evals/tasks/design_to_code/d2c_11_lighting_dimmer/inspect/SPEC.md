# Smart Scene Lighting Dimmer (`d2c_11`)

- **Viewport**: `380x300dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 230 235
capture step_1.png
tap 65 235
capture holdout.png
```

## Measured Mock Calibration (`380x300dp` @ `1.50x` density, `570x450px`)

- **Frame**: `380x300dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#0F172A`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 300] | VStack pad 32/20/48/20 gaps 22,14 align stretch
  G1 group [20.7, 31.3, 338.7, 16.7] width fill | HStack gap 98.7 align start justify space-between
    T1 text [20.7, 32, 200, 14] TS3 18sp w700 #F8FAFC
    T2 text [319.3, 31.3, 40, 16.7] TS2 22.5sp w500 #FBBF24
  S1 surface [20, 70, 340, 112] fill #1E293B radius 14.8 width fill | VStack pad 36/170/30.7/16 gap 13.3 align start
    G2 group [36.7, 105.3, 150.7, 12.7] | HStack gap 4 align start
      T3 text [36.7, 105.3, 108.7, 12.7] TS6 12.5sp w500? #CBD5E1
      T4 text [150, 106, 37.3, 10] TS5 13sp w500? #CBD5E1
    S2 surface [36, 131.3, 154, 20] fill #F59E0B radius 10 (full)
  G3 group [20, 196, 340, 56] width fill | HStack gap 9.3 align stretch
    S3 surface [20, 196, 78, 56] fill #1E293B radius 10.3 | single child pad 24/26/22/26 align-x center align-y center
      T5 text [46, 219.3, 26, 10.7] TS1 14sp w400? #FFFFFF align center
    S4 surface [107.3, 196, 78, 56] fill #D97706 radius 10.3 | single child pad 24/26/22/26.7 align-x center align-y center
      T6 text [134, 219.3, 25.3, 10.7] TS1 14sp w400? #FFFFFF align center
    S5 surface [194.7, 196, 78, 56] fill #1E293B radius 10.3 | single child pad 24/26/22/26 align-x center align-y center
      T7 text [220.7, 219.3, 26, 10.7] TS1 14sp w400? #FFFFFF align center
    S6 surface [282, 196, 78, 56] fill #1E293B radius 10.3 | VStack pad 24/32/2/22.7 gap 9.3 align start
      T8 text [304.7, 219.3, 22.7, 10.7] TS4 14sp w700 #FFFFFF line-height 20
      T9 text [304.7, 239.3, 9.3, 10.7] TS1 14sp w400? #FFFFFF line-height 20
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 14`, line-height `20dp`, `fontWeight: 400` (weight uncertain: confirm against the spec) (used by T5, T6, T7, T9)
  - `TS2`: `fontSize: 22.5`, `fontWeight: 500` (used by T2)
  - `TS3`: `fontSize: 18`, `fontWeight: 700` (used by T1)
  - `TS4`: `fontSize: 14`, line-height `20dp`, `fontWeight: 700` (used by T8)
  - `TS5`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T4)
  - `TS6`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T3)
- **Palette** (role: color):
  - `C1` canvas: `#0F172A`
  - `C2` surface-1: `#1E293B`
  - `C3` accent: `#D97706`
  - `C4` accent: `#F59E0B`
  - `C5` text-primary: `#F8FAFC`
  - `C6` text-secondary: `#CBD5E1`
  - `C7` accent: `#FBBF24`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`380x300dp`), changed region `[36, 31.3, 307.3, 220.7]`
    - T3 text resized `108.67x12.67` → `91.33x12.67` at `[36.7, 105.3, 91.3, 12.7]`
    - T4 text resized `37.33x10` → `77.33x10.67` at `[132.7, 105.3, 77.3, 10.7]`
    - S2 surface resized `154x20` → `231.33x20` at `[36, 131.3, 231.3, 20]`
    - S4 surface fill `#D97706` → `#1E293B` at `[107.3, 196, 78, 56]`
    - S5 surface fill `#1E293B` → `#D97706` at `[194.7, 196, 78, 56]`
- **Ambiguities** (decide explicitly):
  - `A1`: S3 looks like a button or chip (rounded surface with one text label)
  - `A2`: S4 looks like a button or chip (rounded surface with one text label)
  - `A3`: S5 looks like a button or chip (rounded surface with one text label)
  - `A4`: T9 is a single glyph: verify it is text and not a small icon

