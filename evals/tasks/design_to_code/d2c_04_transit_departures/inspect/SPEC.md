# Transit Live Departure Board (`d2c_04`)

- **Viewport**: `400x280dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
```

## Measured Mock Calibration (`400x280dp` @ `1.50x` density, `600x420px`)

- **Frame**: `400x280dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#090D16`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 280] | VStack pad 28/18/18/18 gaps 20,12,12 align stretch
  G1 group [18.7, 27.3, 363.3, 13.3] width fill | HStack gap 118 align end justify space-between
    T1 text [18.7, 27.3, 195.3, 13.3] TS4 17sp w700 #F8FAFC
    T2 text [332, 30, 50, 9.3] TS6 12sp w700 #F59E0B
  S1 surface [18, 60.7, 364, 59.3] fill #1E293B radius 10.3 width fill | HStack pad 12 gaps 12.7,96.7 align center spacer-before [2]
    S2 surface [30, 72, 44, 36] fill #EF4444 radius 8.7 | single child pad 13.3/16/12/14 align-x center align-y center
      T3 text [44, 85.3, 14.7, 10.7] TS1 15sp w700 #FFFFFF align center
    G2 group [86.7, 76, 147.3, 30] | VStack gap 6 align start
      T4 text [86.7, 76, 147.3, 14.7] TS1 15sp w700 #F8FAFC
      G3 group [86.7, 96.7, 128, 9.3] | HStack gap 4 align stretch
        T5 text [86.7, 96.7, 60.7, 9.3] TS2 12.5sp w500? #94A3B8
        T6 text [151.3, 97.3, 63.3, 8.7] TS2 12.5sp w500? #94A3B8
    T7 text [330.7, 84.7, 39.3, 12] TS3 16sp w500 #34D399
  S3 surface [18, 132, 364, 58.7] fill #1E293B radius 10.3 width fill | HStack pad 12 gaps 12,122.7 align center spacer-before [2]
    S4 surface [30, 143.3, 44, 36] fill #F59E0B radius 8.7 | single child pad 13.3/13.3/12/13.3 align-x center align-y center
      T8 text [43.3, 156.7, 17.3, 10.7] TS1 15sp w700 #0F172A align center
    G4 group [86, 147.3, 122, 30] | VStack gap 6 align start
      T9 text [86, 147.3, 110, 14.7] TS1 15sp w700 #F8FAFC
      G5 group [86.7, 168, 121.3, 9.3] | HStack gap 4 align stretch
        T10 text [86.7, 168, 60.7, 9.3] TS2 12.5sp w500? #94A3B8
        T11 text [151.3, 168.7, 56.7, 8.7] TS2 12.5sp w500? #94A3B8
    T12 text [330.7, 155.3, 39.3, 12.7] TS3 16sp w500 #38BDF8
  S5 surface [18, 202.7, 364, 59.3] fill #1E293B radius 10.3 width fill | HStack pad 12 gaps 12.7,102.7 align center spacer-before [2]
    S6 surface [30, 214.7, 44, 36] fill #3B82F6 radius 8.7 | single child pad 13.3/13.3/12/14 align-x center align-y center
      T13 text [44, 228, 16.7, 10.7] TS1 15sp w700 #FFFFFF align center
    G6 group [86.7, 218.7, 132.7, 30] | VStack gap 8 align start
      T14 text [86.7, 218.7, 132.7, 12.7] TS1 15sp w700 #F8FAFC
      G7 group [86.7, 239.3, 121.3, 9.3] | HStack gap 4 align stretch
        T15 text [86.7, 239.3, 60.7, 9.3] TS2 12.5sp w500? #94A3B8
        T16 text [151.3, 240, 56.7, 8.7] TS2 12.5sp w500? #94A3B8
    T17 text [322, 226.7, 48, 12] TS5 16sp w700 #E2E8F0
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 15`, `fontWeight: 700` (used by T3, T4, T8, T9, T13, T14)
  - `TS2`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T5, T6, T10, T11, T15, T16)
  - `TS3`: `fontSize: 16`, `fontWeight: 500` (used by T7, T12)
  - `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
  - `TS5`: `fontSize: 16`, `fontWeight: 700` (used by T17)
  - `TS6`: `fontSize: 12`, `fontWeight: 700` (used by T2)
- **Palette** (role: color):
  - `C1` canvas: `#090D16`
  - `C2` surface-1: `#1E293B`
  - `C3` text-primary: `#F59E0B`
  - `C4` accent: `#3B82F6`
  - `C5` accent: `#EF4444`
  - `C6` text-secondary: `#F8FAFC`
  - `C7` text-3: `#94A3B8`
  - `C8` text-4: `#E2E8F0`
  - `C9` accent: `#34D399`
  - `C10` accent: `#38BDF8`
  - `C11` text-7: `#0F172A`
- **Ambiguities** (decide explicitly):
  - `A1`: S2 looks like a button or chip (rounded surface with one text label)
  - `A2`: S4 looks like a button or chip (rounded surface with one text label)
  - `A3`: S6 looks like a button or chip (rounded surface with one text label)

