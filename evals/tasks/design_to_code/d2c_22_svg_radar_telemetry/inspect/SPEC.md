# SVG Hexagon Performance Radar Card (`d2c_22`)

-   **Viewport**: `400x360dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 200 312
capture step_1.png
tap 325 312
capture holdout.png
```

## Measured Mock Calibration (`400x360dp` @ `1.50x` density, `600x540px`)

-   **Frame**: `400x360dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#0F172A`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 360] | VStack pad 28/18/24/18 gaps 19.3,12 align stretch
  G1 group [18.7, 27.3, 362.7, 13.3] width fill | HStack gap 129.3 align start justify space-between
    T1 text [18.7, 27.3, 131.3, 13.3] TS2 17sp w700 #F8FAFC
    T2 text [279.3, 28.7, 102, 11.3] TS1 14sp w700 #38BDF8
  S1 surface [18, 60, 364, 216] fill #1E293B radius 14.8 width fill | VStack pad 104/113.3/36/113.3 gaps 41.3,22.7,0 align center
    T3 text [196, 164, 8, 8] TS3 11.5sp w700 #F8FAFC align center
    D1 divider [160, 213.3, 80, 1.3] fill #2E3B4F
    D2 divider [131.3, 237.3, 137.3, 1.3] fill #334155
    D3 divider [132, 238.7, 135.3, 0.7] fill #242F42
  G2 group [18, 288, 364, 48] width fill | HStack gap 10.7 align stretch
    S2 surface [18, 288, 114, 48] fill #2563EB radius 10.3 | single child pad 18.7/37.3/16/37.3 align-x center align-y end
      T4 text [55.3, 306.7, 39.3, 14] TS1 14sp w700 #FFFFFF align center
    S3 surface [143.3, 288, 114, 48] fill #1E293B radius 10.3 | single child pad 18.7/32/18/32 align-x center align-y center
      T5 text [176, 306.7, 48.7, 11.3] TS1 14sp w700 #FFFFFF align center
    S4 surface [268, 288, 114, 48] fill #1E293B radius 10.3 | single child pad 20/42.7/18/44 align-x center align-y center
      T6 text [312, 307.3, 27.3, 10.7] TS1 14sp w700 #FFFFFF align center
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T2, T4, T5, T6)
    -   `TS2`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS3`: `fontSize: 11.5`, `fontWeight: 700` (used by T3)
-   **Palette** (role: color):
    -   `C1` canvas: `#0F172A`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#2563EB`
    -   `C4` text-primary: `#F8FAFC`
    -   `C5` divider: `#334155`
    -   `C6` accent: `#38BDF8`
    -   `C7` divider: `#2E3B4F`
    -   `C8` divider: `#242F42`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`400x360dp`), changed region
        `[18, 28.7, 328, 307.3]`
    -   S2 surface fill `#2563EB` → `#1E293B` at `[18, 288, 114, 48]`
    -   S3 surface fill `#1E293B` → `#2563EB` at `[143.3, 288, 114, 48]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: T3 is a single glyph: verify it is text and not a small icon
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
    -   `A4`: S4 looks like a button or chip (rounded surface with one text
        label)
