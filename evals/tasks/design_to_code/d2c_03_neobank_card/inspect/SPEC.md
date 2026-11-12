# Neobank Virtual Metal Card (`d2c_03`)

- **Viewport**: `380x230dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
```

## Measured Mock Calibration (`380x230dp` @ `1.50x` density, `570x345px`)

- **Frame**: `380x230dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#0F172A`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 230] | VStack pad 26/22/22/22 gaps 20,18,15.3,14 align mixed
  G1 group [22, 26, 336, 26] width fill | HStack gap 84 align center justify space-between
    T1 text [22, 34, 138.7, 12] TS3 16sp w500 #F8FAFC
    S1 surface [245.3, 26, 112.7, 26] fill #1E293B radius 13 (full) | single child pad 9.3/10.7/8/10 align-x center align-y center
      T2 text [255.3, 35.3, 92, 8] TS6 11.5sp w700 #38BDF8 align center
  T3 text [22, 72, 117.3, 8.7] TS1 12sp w500? #94A3B8
  G2 group [23.3, 98.7, 164, 32.7] | ZStack (overlap) align mixed
    T4 text [23.3, 98.7, 164, 32.7] TS2 32sp w700 #FFFFFF
    S2 surface [61.3, 102.7, 14.7, 22.7] fill #FFFFFF radius 5.6
  T5 text [72, 146.7, 125.3, 11.3] TS4 14sp w700 #CBD5E1
  S3 surface [22, 172, 336, 36] fill #1E293B radius 8.7 width fill | HStack pad 12/12/10/12 gap 88 align center justify space-between
    T6 text [34.7, 186.7, 88.7, 8.7] TS1 12sp w500? #94A3B8
    T7 text [212, 184.7, 133.3, 13.3] TS5 13sp w700 #34D399
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 12`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T3, T6)
  - `TS2`: `fontSize: 32`, `fontWeight: 700` (used by T4)
  - `TS3`: `fontSize: 16`, `fontWeight: 500` (used by T1)
  - `TS4`: `fontSize: 14`, `fontWeight: 700` (used by T5)
  - `TS5`: `fontSize: 13`, `fontWeight: 700` (used by T7)
  - `TS6`: `fontSize: 11.5`, `fontWeight: 700` (used by T2)
- **Palette** (role: color):
  - `C1` canvas: `#0F172A`
  - `C2` surface-1: `#1E293B`
  - `C3` text-primary: `#F8FAFC`
  - `C4` text-secondary: `#94A3B8`
  - `C5` accent: `#34D399`
  - `C6` text-4: `#CBD5E1`
  - `C7` accent: `#38BDF8`
- **Ambiguities** (decide explicitly):
  - `A1`: S1 looks like a button or chip (rounded surface with one text label)
  - `A2`: children of G2 overlap; use a ZStack / absolute positioning or verify grouping

