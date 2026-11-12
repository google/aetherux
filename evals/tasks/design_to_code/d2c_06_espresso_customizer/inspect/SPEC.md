# Espresso Shot & Milk Customizer (`d2c_06`)

- **Viewport**: `380x320dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 190 118
tap 190 198
capture step_1.png
tap 306 118
tap 306 198
capture holdout.png
```

## Measured Mock Calibration (`380x320dp` @ `1.50x` density, `570x480px`)

- **Frame**: `380x320dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#1C1917`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 320] | VStack pad 28/20/20/20 gaps 26.7,17.3,19.3,17.3,14 align start
  G1 group [20.7, 28, 339.3, 17.3] width fill | HStack gap 116 align start justify space-between
    T1 text [20.7, 29.3, 179.3, 15.3] TS3 19.5sp w700 #FAFAF9
    T2 text [315.3, 28, 44.7, 17.3] TS4 18sp w700 #F59E0B
  T3 text [20.7, 72, 98.7, 8.7] TS2 12sp w700 #A8A29E
  G2 group [20, 98, 340, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [20, 98, 106, 48] fill #D97706 radius 10.3 | single child pad 18/22.7/16/22.7 align-x center align-y end
      T4 text [42.7, 116, 60.7, 14.7] TS1 14sp w700 #FFFFFF align center
    S2 surface [137.3, 98, 106, 48] fill #292524 radius 10.3 | single child pad 18/20/16/20 align-x center align-y end
      T5 text [158, 116, 64.7, 14.7] TS1 14sp w700 #FFFFFF align center
    S3 surface [254, 98, 106, 48] fill #292524 radius 10.3 | single child pad 18/24/16/24 align-x center align-y end
      T6 text [278, 116, 57.3, 14.7] TS1 14sp w700 #FFFFFF align center
  T7 text [20, 165.3, 85.3, 8.7] TS2 12sp w700 #A8A29E
  G3 group [20, 191.3, 340, 48] width fill | HStack gap 10.7 align stretch
    S4 surface [20, 191.3, 106, 48] fill #059669 radius 10.3 | single child pad 18.7/33.3/18/33.3 align-x center align-y center
      T8 text [53.3, 210, 39.3, 11.3] TS1 14sp w700 #FFFFFF align center
    S5 surface [137.3, 191.3, 106, 48] fill #292524 radius 10.3 | single child pad 20/42.7/18/42.7 align-x center align-y center
      T9 text [180, 210.7, 20.7, 10.7] TS5 13sp w700 #FFFFFF align center
    S6 surface [254, 191.3, 106, 48] fill #292524 radius 10.3 | single child pad 18.7/28/18/28 align-x center align-y center
      T10 text [282.7, 210, 48.7, 11.3] TS1 14sp w700 #FFFFFF align center
  S7 surface [20, 253.3, 340, 46.7] fill #292524 radius 12.5 width fill | HStack pad 18/14.7/14.7/14 gap 90.7 align start justify space-between
    T11 text [34, 271.3, 93.3, 14] TS1 14sp w700 #F5F5F4
    T12 text [218, 271.3, 127.3, 11.3] TS1 14sp w700 #34D399
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T4, T5, T6, T8, T10, T11, T12)
  - `TS2`: `fontSize: 12`, `fontWeight: 700` (used by T3, T7)
  - `TS3`: `fontSize: 19.5`, `fontWeight: 700` (used by T1)
  - `TS4`: `fontSize: 18`, `fontWeight: 700` (used by T2)
  - `TS5`: `fontSize: 13`, `fontWeight: 700` (used by T9)
- **Palette** (role: color):
  - `C1` canvas: `#1C1917`
  - `C2` surface-1: `#292524`
  - `C3` accent: `#059669`
  - `C4` accent: `#D97706`
  - `C5` text-primary: `#FAFAF9`
  - `C6` text-secondary: `#A8A29E`
  - `C7` accent: `#34D399`
  - `C8` accent: `#F59E0B`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`380x320dp`), changed region `[20, 30, 340, 255.3]`
    - S1 surface fill `#D97706` → `#292524` at `[20, 98, 106, 48]`
    - S2 surface fill `#292524` → `#D97706` at `[137.3, 98, 106, 48]`
    - S4 surface fill `#059669` → `#292524` at `[20, 191.3, 106, 48]`
    - S5 surface fill `#292524` → `#059669` at `[137.3, 191.3, 106, 48]`
    - T11 text resized `93.33x14` → `100.67x14` at `[34.7, 271.3, 100.7, 14]`
    - T12 text resized `127.33x11.33` → `108.67x11.33` at `[236.7, 271.3, 108.7, 11.3]`
- **Ambiguities** (decide explicitly):
  - `A1`: S1 looks like a button or chip (rounded surface with one text label)
  - `A2`: S2 looks like a button or chip (rounded surface with one text label)
  - `A3`: S3 looks like a button or chip (rounded surface with one text label)
  - `A4`: S4 looks like a button or chip (rounded surface with one text label)
  - `A5`: S5 looks like a button or chip (rounded surface with one text label)
  - `A6`: S6 looks like a button or chip (rounded surface with one text label)

