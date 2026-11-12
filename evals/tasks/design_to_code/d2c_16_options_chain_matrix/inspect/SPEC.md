# Options Chain Strike Matrix (`d2c_16`)

-   **Viewport**: `420x340dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 210 84
capture step_1.png
tap 342 84
capture holdout.png
```

## Measured Mock Calibration (`420x340dp` @ `1.50x` density, `630x510px`)

-   **Frame**: `420x340dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#090D16`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 420, 340] | VStack pad 28/18/30/18 gaps 19.3,28,17.3,8 align center
  G1 group [18.7, 27.3, 382.7, 13.3] width fill | HStack gaps 76,4.7 align start spacer-before [1]
    T1 text [18.7, 27.3, 176.7, 13.3] TS4 17sp w700 #F8FAFC
    T2 text [271.3, 28.7, 58, 10] TS5 13sp w500? #38BDF8
    T3 text [334, 28.7, 67.3, 10] TS6 13sp w700 #38BDF8
  G2 group [18, 60, 384, 48] width fill | HStack gap 12 align stretch
    S1 surface [18, 60, 120, 48] fill #2563EB radius 10.3 | single child pad 20/44/18/44 align-x center align-y center
      T4 text [62, 79.3, 32.7, 10.7] TS1 14sp w700 #FFFFFF align center
    S2 surface [150, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 18.7/38/16/37.3 align-x center align-y end
      T5 text [187.3, 78.7, 44.7, 14] TS1 14sp w700 #FFFFFF align center
    S3 surface [282, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 18.7/34/16/34.7 align-x center align-y end
      T6 text [316.7, 78.7, 51.3, 14] TS1 14sp w700 #FFFFFF align center
  G3 group [30, 136, 360, 8.7] | HStack gap 66.7 align stretch
    T7 text [30, 136, 46.7, 8.7] TS3 11.5sp w700 #94A3B8
    T8 text [144, 136, 36.7, 8.7] TS3 11.5sp w700 #94A3B8
    T9 text [247.3, 136, 44.7, 8.7] TS7 11.5sp w500? #94A3B8
    T10 text [358.7, 136, 31.3, 8] TS3 11.5sp w700 #94A3B8
  S4 surface [30, 162, 360, 44] fill #064E3B radius 8.7 | HStack pad 16/12/14.7/12 gap 58 align end justify center
    T11 text [42.7, 178, 34.7, 12.7] TS1 14sp w700 #34D399
    T12 text [135.3, 177.3, 58.7, 14] TS1 14sp w700 #FFFFFF
    T13 text [252.7, 177.3, 35.3, 14] TS1 14sp w700 #F87171
    T14 text [344.7, 180, 33.3, 10] TS2 12sp w700 #A7F3D0
  R1 repeat x2 vertical pitch 52 [30, 214, 360, 96]
    S5 surface [30, 214, 360, 44] fill #1E293B radius 8.7 | HStack pad 16/12/14.7/12 gap 56 align end justify center
      T15 text [42.7, 229.3, 34.7, 14] TS1 14sp w700 #34D399
      T16 text [134, 229.3, 63.3, 14] TS1 14sp w700 #38BDF8
      T17 text [254, 229.3, 35.3, 14] TS1 14sp w700 #F87171
      T18 text [344.7, 232, 33.3, 10] TS2 12sp w700 #CBD5E1
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T4, T5, T6, T11, T12,
        T13, T15, T16, T17)
    -   `TS2`: `fontSize: 12`, `fontWeight: 700` (used by T14, T18)
    -   `TS3`: `fontSize: 11.5`, `fontWeight: 700` (used by T7, T8, T10)
    -   `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS5`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T2)
    -   `TS6`: `fontSize: 13`, `fontWeight: 700` (used by T3)
    -   `TS7`: `fontSize: 11.5`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T9)
-   **Palette** (role: color):
    -   `C1` canvas: `#090D16`
    -   `C2` surface-1: `#1E293B`
    -   `C3` surface-2: `#064E3B`
    -   `C4` accent: `#2563EB`
    -   `C5` text-primary: `#F8FAFC`
    -   `C6` accent: `#38BDF8`
    -   `C7` text-3: `#94A3B8`
    -   `C8` accent: `#34D399`
    -   `C9` accent: `#F87171`
    -   `C10` accent: `#A7F3D0`
    -   `C11` text-7: `#CBD5E1`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x340dp`), changed region
        `[18, 28.7, 383.3, 265.3]`
    -   T2 text moved `271.33,28.67` → `305.33,28.67` at `[305.3, 28.7, 58, 10]`
    -   T3 text resized `67.33x10` → `33.33x10` at `[368, 28.7, 33.3, 10]`
    -   S1 surface fill `#2563EB` → `#1E293B` at `[18, 60, 120, 48]`
    -   S2 surface fill `#1E293B` → `#2563EB` at `[150, 60, 120, 48]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
