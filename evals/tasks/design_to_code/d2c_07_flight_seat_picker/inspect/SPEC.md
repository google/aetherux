# Cabin Seat Map Picker (`d2c_07`)

- **Viewport**: `380x340dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 265 130
capture step_1.png
tap 115 210
capture holdout.png
```

## Measured Mock Calibration (`380x340dp` @ `1.50x` density, `570x510px`)

- **Frame**: `380x340dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#0F172A`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 340] | VStack pad 32/20/50/20 gaps 24,14,14 align stretch
  G1 group [20, 32, 340, 14] width fill | HStack gap 96 align start justify space-between
    T1 text [20, 32, 189.3, 14] TS1 18sp w700 #F8FAFC
    T2 text [306, 33.3, 54, 10.7] TS3 14sp w700 #38BDF8
  G2 group [20, 70, 340, 68] width fill | HStack gap 20 align stretch justify space-between
    S1 surface [20, 70, 160, 68] fill #2563EB radius 12.5 | VStack pad 18.7/24/14.7/25.3 gap 12 align center
      G3 group [45.3, 88.7, 110.7, 14] width fill | HStack gap 6 align stretch
        T3 text [45.3, 88.7, 30.7, 13.3] TS1 18sp w700 #FFFFFF
        T4 text [82, 88.7, 74, 14] TS1 18sp w700 #FFFFFF
      T5 text [72, 114, 56.7, 9.3] TS2 12.5sp w500? #CBD5E1 align center
    S2 surface [200, 70, 160, 68] fill #1E293B radius 12.5 | VStack pad 18.7/36/14.7/36 gap 10.7 align end
      G4 group [238.7, 88.7, 84.7, 14] | HStack gap 6 align stretch
        T6 text [238.7, 88.7, 30, 13.3] TS1 18sp w700 #FFFFFF
        T7 text [274.7, 88.7, 48.7, 14] TS1 18sp w700 #FFFFFF
      T8 text [236.7, 113.3, 86.7, 10] TS2 12.5sp w500? #CBD5E1 align end
  G5 group [20, 152, 340, 68] width fill | HStack gap 20 align stretch justify space-between
    S3 surface [20, 152, 160, 68] fill #1E293B radius 12.5 | VStack pad 20/24/14/24 gap 10.7 align center
      G6 group [44.7, 171.3, 111.3, 14] width fill | HStack gap 6 align stretch
        T9 text [44.7, 171.3, 31.3, 13.3] TS1 18sp w700 #FFFFFF
        T10 text [82, 171.3, 74, 14] TS1 18sp w700 #FFFFFF
      T11 text [54, 196, 92, 10] TS2 12.5sp w500? #CBD5E1 align center
    S4 surface [200, 152, 160, 68] fill #1E293B radius 12.5 | VStack pad 20/28/12/28 gap 10.7 align center
      G7 group [238, 171.3, 85.3, 14] | HStack gap 6 align stretch
        T12 text [238, 171.3, 30.7, 13.3] TS1 18sp w700 #FFFFFF
        T13 text [274.7, 171.3, 48.7, 14] TS1 18sp w700 #FFFFFF
      T14 text [227.3, 196, 105.3, 11.3] TS2 12.5sp w500? #CBD5E1 align center
  S5 surface [20, 234, 340, 56] fill #1E293B radius 12.5 width fill | HStack pad 22.7/16/22/16 gap 70.7 align stretch justify space-between
    T15 text [36, 256.7, 115.3, 11.3] TS3 14sp w700 #F8FAFC height fill
    T16 text [222, 256.7, 121.3, 11.3] TS3 14sp w700 #34D399 height fill
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 18`, `fontWeight: 700` (used by T1, T3, T4, T6, T7, T9, T10, T12, T13)
  - `TS2`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T5, T8, T11, T14)
  - `TS3`: `fontSize: 14`, `fontWeight: 700` (used by T2, T15, T16)
- **Palette** (role: color):
  - `C1` canvas: `#0F172A`
  - `C2` surface-1: `#1E293B`
  - `C3` accent: `#2563EB`
  - `C4` text-primary: `#F8FAFC`
  - `C5` text-secondary: `#CBD5E1`
  - `C6` accent: `#34D399`
  - `C7` accent: `#38BDF8`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`380x340dp`), changed region `[20, 33.3, 340, 234]`
    - S1 surface fill `#2563EB` → `#1E293B` at `[20, 70, 160, 68]`
    - S2 surface fill `#1E293B` → `#2563EB` at `[200, 70, 160, 68]`

