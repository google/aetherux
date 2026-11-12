# SVG Portfolio Area & Sparkline Card (`d2c_21`)

-   **Viewport**: `420x340dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 210 294
capture step_1.png
tap 342 294
capture holdout.png
```

## Measured Mock Calibration (`420x340dp` @ `1.50x` density, `630x510px`)

-   **Frame**: `420x340dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#090D16`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 420, 340] | VStack pad 24/18/22/18 gaps 15.3,12 align stretch
  G1 group [18.7, 24, 382.7, 22.7] width fill | HStack gap 210.7 align center justify space-between
    T1 text [18.7, 24, 92.7, 22.7] TS2 21.5sp w500 #F8FAFC
    T2 text [322, 30, 79.3, 10] TS3 12sp w700 #34D399
  S1 surface [18, 62, 384, 196] fill #111827 radius 14 width fill | VStack pad 60/24/36/24 align stretch
    R1 repeat x3 vertical pitch 50 [42, 121.3, 336, 101.3] width fill
      D1 divider [42, 121.3, 336, 1.3] fill #1B2536
  G2 group [18, 270, 384, 48] width fill | HStack gap 12 align stretch
    S2 surface [18, 270, 120, 48] fill #059669 radius 10.3 | single child pad 20/52/18.7/52 align-x center align-y center
      T3 text [70, 289.3, 16, 10] TS1 14sp w700 #FFFFFF align center
    S3 surface [150, 270, 120, 48] fill #1E293B radius 10.3 | single child pad 20/50.7/18.7/50.7 align-x center align-y center
      T4 text [200.7, 289.3, 18.7, 10] TS1 14sp w700 #FFFFFF align center
    S4 surface [282, 270, 120, 48] fill #1E293B radius 10.3 | single child pad 20/52/18.7/52 align-x center align-y center
      T5 text [334.7, 289.3, 16, 10] TS1 14sp w700 #FFFFFF align center
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T3, T4, T5)
    -   `TS2`: `fontSize: 21.5`, `fontWeight: 500` (used by T1)
    -   `TS3`: `fontSize: 12`, `fontWeight: 700` (used by T2)
-   **Palette** (role: color):
    -   `C1` canvas: `#090D16`
    -   `C2` surface-1: `#111827`
    -   `C3` surface-2: `#1B2536`
    -   `C4` accent: `#059669`
    -   `C5` text-primary: `#F8FAFC`
    -   `C6` accent: `#34D399`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x340dp`), changed region
        `[18, 26.7, 383.3, 291.3]`
    -   T2 text resized `79.33x10` → `56.67x10` at `[344.7, 30, 56.7, 10]`
    -   S2 surface fill `#059669` → `#1E293B` at `[18, 270, 120, 48]`
    -   S3 surface fill `#1E293B` → `#059669` at `[150, 270, 120, 48]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S3 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S4 looks like a button or chip (rounded surface with one text
        label)
