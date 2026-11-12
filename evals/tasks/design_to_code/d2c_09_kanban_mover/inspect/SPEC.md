# Kanban Sprint Status Switcher (`d2c_09`)

- **Viewport**: `400x320dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 200 84
capture step_1.png
tap 320 84
capture holdout.png
```

## Measured Mock Calibration (`400x320dp` @ `1.50x` density, `600x480px`)

- **Frame**: `400x320dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#0F172A`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 320] | VStack pad 28/18/24/18 gaps 22,14 align stretch
  G1 group [18.7, 28, 362.7, 14] width fill | HStack gap 128 align stretch justify space-between
    T1 text [18.7, 28, 141.3, 13.3] TS5 17sp w700 #F8FAFC
    T2 text [288, 29.3, 93.3, 12.7] TS2 13.5sp w700 #38BDF8
  G2 group [18, 64, 364, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [18, 64, 114, 48] fill #475569 radius 10.3 | single child pad 18.7/32/16/32 align-x center align-y end
      T3 text [50.7, 82.7, 49.3, 14] TS1 14sp w700 #FFFFFF align center
    S2 surface [143.3, 64, 114, 48] fill #1E293B radius 10.3 | single child pad 18.7/37.3/18/36 align-x center align-y center
      T4 text [180, 82.7, 40, 11.3] TS2 13.5sp w700 #FFFFFF align center
    S3 surface [268, 64, 114, 48] fill #1E293B radius 10.3 | single child pad 20/40/18/41.3 align-x center align-y center
      T5 text [309.3, 83.3, 32, 10.7] TS1 14sp w700 #FFFFFF align center
  S4 surface [18, 126, 364, 170] fill #1E293B radius 12.5 width fill | VStack pad 21.3/16/18/16 gap 45.3 align start
    G3 group [34, 147.3, 331.3, 11.3] width fill | HStack gap 200 align start justify space-between
      T6 text [34, 147.3, 86, 9.3] TS6 13sp w700 #94A3B8
      T7 text [320.7, 148.7, 44.7, 10] TS7 12sp w700 #FBBF24
    T8 text [34.7, 204, 207.3, 14.7] TS4 18.5sp w700 #F8FAFC
    G4 group [34.7, 266, 249.3, 12] | HStack gap 5.3 align start
      T9 text [34.7, 266, 164.7, 10] TS3 12.5sp w500? #CBD5E1
      T10 text [204.7, 266, 79.3, 12] TS3 12.5sp w500? #CBD5E1
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T3, T5)
  - `TS2`: `fontSize: 13.5`, `fontWeight: 700` (used by T2, T4)
  - `TS3`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T9, T10)
  - `TS4`: `fontSize: 18.5`, `fontWeight: 700` (used by T8)
  - `TS5`: `fontSize: 17`, `fontWeight: 700` (used by T1)
  - `TS6`: `fontSize: 13`, `fontWeight: 700` (used by T6)
  - `TS7`: `fontSize: 12`, `fontWeight: 700` (used by T7)
- **Palette** (role: color):
  - `C1` canvas: `#0F172A`
  - `C2` surface-1: `#1E293B`
  - `C3` surface-2: `#475569`
  - `C4` text-primary: `#F8FAFC`
  - `C5` text-secondary: `#CBD5E1`
  - `C6` text-3: `#94A3B8`
  - `C7` accent: `#38BDF8`
  - `C8` accent: `#FBBF24`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`400x320dp`), changed region `[18, 29.3, 363.3, 192.7]`
    - T2 text resized `93.33x12.67` → `85.33x10.67` at `[296, 29.3, 85.3, 10.7]`
    - S1 surface fill `#475569` → `#1E293B` at `[18, 64, 114, 48]`
    - S2 surface fill `#1E293B` → `#0284C7` at `[143.3, 64, 114, 48]`
    - T7 text color `#FBBF24` → `#38BDF8` at `[309.3, 148.7, 56.7, 8.7]`
    - T7 text resized `44.67x10` → `56.67x8.67` at `[309.3, 148.7, 56.7, 8.7]`
    - T8 text resized `207.33x14.67` → `256.67x18` at `[34.7, 204, 256.7, 18]`
- **Ambiguities** (decide explicitly):
  - `A1`: S1 looks like a button or chip (rounded surface with one text label)
  - `A2`: S2 looks like a button or chip (rounded surface with one text label)
  - `A3`: S3 looks like a button or chip (rounded surface with one text label)

