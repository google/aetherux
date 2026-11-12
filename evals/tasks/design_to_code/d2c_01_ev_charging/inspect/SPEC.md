# EV Fast Charging Status Card (`d2c_01`)

- **Viewport**: `380x240dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
```

## Measured Mock Calibration (`380x240dp` @ `1.50x` density, `570x360px`)

- **Frame**: `380x240dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#0F172A`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 380, 240] | VStack pad 24/20/20/20 gaps 31.3,14.7,14 align mixed
  G1 group [20.7, 23.3, 339.3, 26] width fill | HStack gaps 6.7,36 align center spacer-before [2]
    T1 text [20.7, 30, 67.3, 14] TS3 18sp w700 #F8FAFC
    T2 text [94.7, 30, 136.7, 14] TS3 18sp w700 #F8FAFC
    S1 surface [267.3, 23.3, 92.7, 26] fill #064E3B radius 13 (full) | single child pad 8/10/8/10.7 align-x center align-y center
      T3 text [278, 32, 72, 9.3] TS7 12sp w700 #34D399 align center
  G2 group [22, 80.7, 279.3, 32.7] | HStack gap 6 align mixed
    G3 group [22, 80.7, 179.3, 32.7] | ZStack (overlap) align mixed
      T4 text [22, 80.7, 179.3, 32.7] TS5 19sp w700 #38BDF8
      S2 surface [22, 81.3, 18.7, 28.7] fill #38BDF8 radii 8.7/8.7/6.4/7.2
    T5 text [207.3, 99.3, 94, 10.7] TS6 15sp w400? #94A3B8
  G4 group [20, 128, 340, 14] width fill | ZStack (overlap) align mixed
    S3 surface [20, 128, 277.3, 14] fill #10B981 radii 7/5.6/5.6/7 | single child pad 0/0/0/272 align-x end align-y start
      T6 text [292.7, 128, 5.3, 14] TS4 19.5sp w700 #10B981 align end
    S4 surface [294, 128, 66, 14] fill #1E293B radii 0/7/7/0
  G5 group [20, 156, 340, 64] width fill | HStack gap 10.7 align stretch
    R1 repeat x2 horizontal pitch 117.3 [20, 156, 223.3, 64]
      S5 surface [20, 156, 106, 64] fill #1E293B radius 10.3 | VStack pad 16/28/16/10 gap 10 align start justify center
        T7 text [30.7, 172.7, 53.3, 8] TS2 11.5sp w500? #94A3B8
        T8 text [30, 190.7, 68, 12.7] TS1 16sp w500 #F8FAFC
    S6 surface [254, 156, 106, 64] fill #1E293B radius 10.3 | VStack pad 16/32/16/10.7 gap 8 align start justify center
      T9 text [264.7, 172.7, 64, 8] TS2 11.5sp w500? #94A3B8
      T10 text [264.7, 189.3, 50, 15.3] TS1 16sp w500 #34D399
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 16`, `fontWeight: 500` (used by T8, T10)
  - `TS2`: `fontSize: 11.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T7, T9)
  - `TS3`: `fontSize: 18`, `fontWeight: 700` (used by T1, T2)
  - `TS4`: `fontSize: 19.5`, `fontWeight: 700` (used by T6)
  - `TS5`: `fontSize: 19`, `fontWeight: 700` (used by T4)
  - `TS6`: `fontSize: 15`, `fontWeight: 400` (weight uncertain: confirm against the spec) (used by T5)
  - `TS7`: `fontSize: 12`, `fontWeight: 700` (used by T3)
- **Palette** (role: color):
  - `C1` canvas: `#0F172A`
  - `C2` surface-1: `#1E293B`
  - `C3` text-primary: `#10B981`
  - `C4` surface-2: `#064E3B`
  - `C5` accent: `#38BDF8`
  - `C6` text-3: `#F8FAFC`
  - `C7` text-4: `#94A3B8`
  - `C8` accent: `#34D399`
- **Ambiguities** (decide explicitly):
  - `A1`: S1 looks like a button or chip (rounded surface with one text label)
  - `A2`: children of G3 overlap; use a ZStack / absolute positioning or verify grouping
  - `A3`: children of G4 overlap; use a ZStack / absolute positioning or verify grouping
  - `A4`: S3 looks like a button or chip (rounded surface with one text label)
  - `A5`: T6 is a single glyph: verify it is text and not a small icon

