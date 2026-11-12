# Smart Lock Security Access Log (`d2c_05`)

- **Viewport**: `380x300dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
```

## Measured Mock Calibration (`380x300dp` @ `1.50x` density, `570x450px`)

- **Frame**: `380x300dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#111827`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 300] | VStack pad 18/18/24/18 gap 12 align stretch
  S1 surface [18, 18, 344, 54] fill #064E3B radius 12.5 width fill | VStack pad 13.3/16/8/14.7 gap 2 align start
    G1 group [32.7, 31.3, 314, 18.7] width fill | HStack gap 117.3 align mixed justify space-between
      T1 text [32.7, 31.3, 150, 12] TS4 15sp w700 #ECFDF5
      T2 text [300, 40.7, 46.7, 9.3] TS5 13sp w700 #34D399
    G2 group [32.7, 52, 181.3, 12] | HStack gap 4 align start
      T3 text [32.7, 52, 102.7, 12] TS1 12.5sp w500? #6EE7B7
      T4 text [138.7, 52, 75.3, 9.3] TS1 12.5sp w500? #6EE7B7
  S2 surface [18, 84, 344, 56] fill #1F2937 radius 10.3 width fill | VStack pad 14/12/12/12 gap 0 align start justify center
    G3 group [30.7, 98, 318.7, 19.3] width fill | HStack gaps 5.3,119.3 align mixed spacer-before [2]
      T5 text [30.7, 98, 63.3, 14] TS2 14sp w700 #F9FAFB
      T6 text [99.3, 98, 80, 14] TS2 14sp w700 #F9FAFB
      T7 text [298.7, 108.7, 50.7, 8.7] TS3 12sp w700 #38BDF8
    T8 text [30.7, 118, 118, 9.3] TS1 12.5sp w500? #9CA3AF
  S3 surface [18, 152, 344, 56] fill #1F2937 radius 10.3 width fill | VStack pad 14/12/10/12 gap 0 align start
    G4 group [30.7, 166, 318.7, 20] width fill | HStack gap 150.7 align mixed justify space-between
      T9 text [30.7, 166, 117.3, 11.3] TS2 14sp w700 #F9FAFB
      T10 text [298.7, 176.7, 50.7, 9.3] TS3 12sp w700 #FBBF24
    T11 text [30.7, 186, 120, 12] TS1 12.5sp w500? #9CA3AF
  S4 surface [18, 220, 344, 56] fill #1F2937 radius 10.3 width fill | VStack pad 14/12/10/12 gap 0 align start
    G5 group [30.7, 234, 318.7, 19.3] width fill | HStack gap 128 align mixed justify space-between
      T12 text [30.7, 234, 140.7, 14] TS2 14sp w700 #F9FAFB
      T13 text [299.3, 244.7, 50, 8.7] TS3 12sp w700 #A78BFA
    T14 text [30.7, 254, 123.3, 12] TS1 12.5sp w500? #9CA3AF
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T3, T4, T8, T11, T14)
  - `TS2`: `fontSize: 14`, `fontWeight: 700` (used by T5, T6, T9, T12)
  - `TS3`: `fontSize: 12`, `fontWeight: 700` (used by T7, T10, T13)
  - `TS4`: `fontSize: 15`, `fontWeight: 700` (used by T1)
  - `TS5`: `fontSize: 13`, `fontWeight: 700` (used by T2)
- **Palette** (role: color):
  - `C1` canvas: `#111827`
  - `C2` surface-1: `#1F2937`
  - `C3` surface-2: `#064E3B`
  - `C4` text-primary: `#9CA3AF`
  - `C5` text-secondary: `#F9FAFB`
  - `C6` accent: `#6EE7B7`
  - `C7` text-4: `#ECFDF5`
  - `C8` accent: `#38BDF8`
  - `C9` accent: `#A78BFA`
  - `C10` accent: `#34D399`
  - `C11` accent: `#FBBF24`

