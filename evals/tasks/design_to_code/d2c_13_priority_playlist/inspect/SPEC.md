# Priority Queue Filter & Order (`d2c_13`)

- **Viewport**: `380x320dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 190 84
capture step_1.png
tap 305 84
capture holdout.png
```

## Measured Mock Calibration (`380x320dp` @ `1.50x` density, `570x480px`)

- **Frame**: `380x320dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#111827`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 320] | VStack pad 28/18/22/18 gaps 19.3,10,10,10 align stretch
  G1 group [18.7, 28, 342.7, 14.7] width fill | HStack gap 166 align start justify space-between
    T1 text [18.7, 28, 119.3, 14.7] TS4 17sp w700 #F9FAFB
    T2 text [304, 29.3, 57.3, 10.7] TS3 13sp w700 #34D399
  G2 group [18, 62, 344, 50] width fill | HStack gap 10 align start
    S1 surface [18, 62, 108, 48] fill #4F46E5 radius 10.3 | single child pad 18/34.7/16/36 align-x center align-y end
      T3 text [53.3, 80, 38, 14.7] TS1 14sp w700 #FFFFFF align center
    S2 surface [136, 62, 108, 48] fill #1F2937 radius 10.3 | single child pad 18.7/32/18/30.7 align-x center align-y center
      T4 text [166.7, 80.7, 46, 11.3] TS1 14sp w700 #FFFFFF align center
    G3 group [254, 62, 108, 50] | ZStack (overlap) align mixed
      S3 surface [254, 62, 108, 48] fill #1F2937 radius 10.3 | single child pad 20/30/16/26.7 align-x start align-y end
        T5 text [280.7, 81.3, 51.3, 13.3] TS1 14sp w700 #FFFFFF line-height 20
      T6 text [280, 102, 4.7, 10] TS3 13sp w700 #FFFFFF line-height 20
  S4 surface [18, 122, 344, 52] fill #1F2937 radius 10.3 width fill | HStack pad 20/14.7/17.3/14.7 gap 88 align center justify space-between
    T7 text [32.7, 142.7, 140, 14] TS1 14sp w700 #F9FAFB
    T8 text [260.7, 144.7, 86.7, 8.7] TS2 12sp w700 #38BDF8
  S5 surface [18, 184, 344, 52] fill #1F2937 radius 10.3 width fill | HStack pad 21.3/16/20/14 gap 104 align stretch justify space-between
    T9 text [32, 205.3, 142.7, 10.7] TS5 13.5sp w700 #F9FAFB height fill
    T10 text [279.3, 206.7, 66.7, 9.3] TS2 12sp w700 #FBBF24 height fill
  S6 surface [18, 246, 344, 52] fill #1F2937 radius 10.3 width fill | HStack pad 20/14.7/20/14 gap 108 align end justify space-between
    T11 text [32, 266.7, 158.7, 11.3] TS1 14sp w700 #F9FAFB
    T12 text [298, 268.7, 49.3, 8.7] TS2 12sp w700 #34D399
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 14`, line-height `20dp`, `fontWeight: 700` (used by T3, T4, T5, T7, T11)
  - `TS2`: `fontSize: 12`, `fontWeight: 700` (used by T8, T10, T12)
  - `TS3`: `fontSize: 13`, line-height `20dp`, `fontWeight: 700` (used by T2, T6)
  - `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
  - `TS5`: `fontSize: 13.5`, `fontWeight: 700` (used by T9)
- **Palette** (role: color):
  - `C1` canvas: `#111827`
  - `C2` surface-1: `#1F2937`
  - `C3` accent: `#4F46E5`
  - `C4` text-primary: `#F9FAFB`
  - `C5` accent: `#34D399`
  - `C6` accent: `#38BDF8`
  - `C7` accent: `#FBBF24`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`380x320dp`), changed region `[18, 29.3, 343.3, 186.7]`
    - T2 text resized `57.33x10.67` → `85.33x10.67` at `[276, 29.3, 85.3, 10.7]`
    - S1 surface fill `#4F46E5` → `#1F2937` at `[18, 62, 108, 48]`
    - S2 surface fill `#1F2937` → `#4F46E5` at `[136, 62, 108, 48]`
    - T9 text resized `142.67x10.67` → `185.33x11.33` at `[32, 204.7, 185.3, 11.3]`
- **Ambiguities** (decide explicitly):
  - `A1`: S1 looks like a button or chip (rounded surface with one text label)
  - `A2`: S2 looks like a button or chip (rounded surface with one text label)
  - `A3`: children of G3 overlap; use a ZStack / absolute positioning or verify grouping
  - `A4`: T6 is a single glyph: verify it is text and not a small icon

