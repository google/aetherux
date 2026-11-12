# SVG Home Solar & Grid Power Flow (`d2c_25`)

-   **Viewport**: `420x350dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 210 84
capture step_1.png
tap 342 84
capture holdout.png
```

## Measured Mock Calibration (`420x350dp` @ `1.50x` density, `630x525px`)

-   **Frame**: `420x350dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#090D16`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 420, 350] | VStack pad 28/18/18/18 gaps 19.3,12 align stretch
  G1 group [18.7, 27.3, 382.7, 13.3] width fill | HStack gap 97.3 align start justify space-between
    T1 text [18.7, 27.3, 172.7, 13.3] TS2 17sp w700 #F8FAFC
    T2 text [288.7, 28, 112.7, 10.7] TS1 13sp w700 #34D399
  G2 group [18, 60, 384, 48] width fill | HStack gap 12 align stretch
    S1 surface [18, 60, 120, 48] fill #059669 radius 10.3 | single child pad 20/32/18/33.3 align-x center align-y center
      T3 text [51.3, 79.3, 54, 10.7] TS3 13.5sp w700 #FFFFFF align center
    S2 surface [150, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 20/37.3/16/37.3 align-x center align-y end
      T4 text [187.3, 79.3, 45.3, 12.7] TS5 12.5sp w700 #FFFFFF align center
    S3 surface [282, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 20/38.7/16/40 align-x center align-y end
      T5 text [321.3, 79.3, 42, 12.7] TS1 13sp w700 #FFFFFF align center
  S4 surface [18, 120, 384, 212] fill #111827 radius 14 width fill | VStack pad 26/14.7/18/14.7 gap 64 align mixed
    G3 group [70, 146, 276, 94] | HStack gaps 74,78 align center
      S5 surface [70, 171.3, 44, 43.3] fill #F59E0B radius 21.7 (full)
      S6 surface [188, 170.7, 44, 44.7] fill #1E293B radius 11.8
      G4 group [310, 146, 36, 94] | VStack gap 22 align stretch
        S7 surface [310, 146, 36, 36] fill #0284C7 radii 18/18/18/14.8
        S8 surface [310, 204, 36, 36] fill #059669 radii 14.8/18/18/18
    G5 group [32.7, 303.3, 354.7, 10.7] width fill | HStack gap 72 align stretch
      T6 text [32.7, 303.3, 64, 10.7] TS1 13sp w700 #FBBF24
      T7 text [169.3, 303.3, 83.3, 10.7] TS1 13sp w700 #38BDF8
      T8 text [324.7, 304, 62.7, 10] TS4 13sp w500? #34D399
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13`, `fontWeight: 700` (used by T2, T5, T6, T7)
    -   `TS2`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS3`: `fontSize: 13.5`, `fontWeight: 700` (used by T3)
    -   `TS4`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T8)
    -   `TS5`: `fontSize: 12.5`, `fontWeight: 700` (used by T4)
-   **Palette** (role: color):
    -   `C1` canvas: `#090D16`
    -   `C2` surface-1: `#111827`
    -   `C3` surface-2: `#1E293B`
    -   `C4` accent: `#059669`
    -   `C5` accent: `#F59E0B`
    -   `C6` accent: `#0284C7`
    -   `C7` text-primary: `#F8FAFC`
    -   `C8` accent: `#34D399`
    -   `C9` accent: `#38BDF8`
    -   `C10` accent: `#FBBF24`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x350dp`), changed region
        `[18, 28, 384, 286]`
    -   T2 text resized `112.67x10.67` → `129.33x10` at
        `[272.7, 28.7, 129.3, 10]`
    -   S1 surface fill `#059669` → `#1E293B` at `[18, 60, 120, 48]`
    -   S2 surface fill `#1E293B` → `#2563EB` at `[150, 60, 120, 48]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
