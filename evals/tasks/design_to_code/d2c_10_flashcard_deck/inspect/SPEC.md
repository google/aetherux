# Spaced Repetition Flashcard (`d2c_10`)

- **Viewport**: `380x300dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 110 245
capture step_1.png
tap 270 245
capture holdout.png
```

## Measured Mock Calibration (`380x300dp` @ `1.50x` density, `570x450px`)

- **Frame**: `380x300dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#111827`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 300] | VStack pad 30/20/20/20 gaps 21.3,14 align stretch
  G1 group [20.7, 30, 339.3, 12.7] width fill | HStack gaps 5.3,78 align start spacer-before [2]
    T1 text [20.7, 30, 156.7, 12] TS1 15sp w700 #E5E7EB
    T2 text [182.7, 30, 46.7, 12.7] TS1 15sp w700 #E5E7EB
    T3 text [307.3, 30.7, 52.7, 10] TS5 13sp w700 #60A5FA
  S1 surface [20, 64, 340, 150] fill #1F2937 radius 14 width fill | VStack pad 41.3/64/37.3/18 gaps 12,14.7 align mixed
    T4 text [38, 105.3, 222.7, 14.7] TS3 19sp w700 #F9FAFB
    T5 text [38.7, 132, 88.7, 17.3] TS4 17sp w700 #F9FAFB
    T6 text [82.7, 164, 213.3, 12.7] TS6 12.5sp w500? #9CA3AF
  G2 group [20, 228, 340, 52] width fill | HStack gap 12 align stretch
    S2 surface [20, 228, 164, 52] fill #2563EB radius 10.3 | single child pad 20/36/20/36 align-x center align-y center
      T7 text [56.7, 248.7, 91.3, 11.3] TS2 14sp w700 #FFFFFF align center
    S3 surface [196, 228, 164, 52] fill #059669 radius 10.3 | single child pad 20/36/20/36 align-x center align-y center
      T8 text [231.3, 248.7, 93.3, 11.3] TS2 14sp w700 #FFFFFF align center
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 15`, `fontWeight: 700` (used by T1, T2)
  - `TS2`: `fontSize: 14`, `fontWeight: 700` (used by T7, T8)
  - `TS3`: `fontSize: 19`, `fontWeight: 700` (used by T4)
  - `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T5)
  - `TS5`: `fontSize: 13`, `fontWeight: 700` (used by T3)
  - `TS6`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T6)
- **Palette** (role: color):
  - `C1` canvas: `#111827`
  - `C2` surface-1: `#1F2937`
  - `C3` accent: `#059669`
  - `C4` accent: `#2563EB`
  - `C5` text-primary: `#F9FAFB`
  - `C6` text-secondary: `#9CA3AF`
  - `C7` text-3: `#E5E7EB`
  - `C8` accent: `#60A5FA`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`380x300dp`), changed region `[38, 30.7, 322, 146]`
    - T4 text resized `222.67x14.67` → `280x18` at `[38.7, 105.3, 280, 18]`
    - T5 text resized `88.67x17.33` → `74.67x14.67` at `[38, 131.3, 74.7, 14.7]`
    - T6 text resized `213.33x12.67` → `284x12.67` at `[48, 164, 284, 12.7]`
- **Ambiguities** (decide explicitly):
  - `A1`: S2 looks like a button or chip (rounded surface with one text label)
  - `A2`: S3 looks like a button or chip (rounded surface with one text label)

