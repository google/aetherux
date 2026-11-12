# SVG EV Charging Curve & Thermal Telemetry (`d2c_23`)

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
F0 frame [0, 0, 420, 340] | VStack pad 28/18/18/18 gaps 19.3,12 align stretch
  G1 group [18.7, 27.3, 382.7, 13.3] width fill | HStack gap 140 align start justify space-between
    T1 text [18.7, 27.3, 154, 13.3] TS3 17sp w700 #F8FAFC
    T2 text [312, 28, 89.3, 10] TS1 13sp w700 #38BDF8
  G2 group [18, 60, 384, 48] width fill | HStack gap 12 align stretch
    S1 surface [18, 60, 120, 48] fill #0284C7 radius 10.3 | single child pad 20/34.7/18/34.7 align-x center align-y center
      T3 text [52.7, 79.3, 50.7, 10.7] TS1 13sp w700 #FFFFFF align center
    S2 surface [150, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 20/22/16/21.3 align-x center align-y end
      T4 text [171.3, 79.3, 76.7, 12.7] TS2 12sp w700 #FFFFFF align center
    S3 surface [282, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 20/34/18/34 align-x center align-y center
      T5 text [316, 80, 52, 10] TS2 12sp w700 #FFFFFF align center
  S4 surface [18, 120, 384, 202] fill #111827 radius 14 width fill | VStack pad 44/26/14.7/30 gaps 54,54,0,19.3 align mixed
    D1 divider [48, 164, 328, 1.3] fill #1B2536 width fill
    D2 divider [48, 219.3, 328, 0.7] fill #1E293B width fill
    D3 divider [48, 274, 328, 1.3] fill #334155 width fill
    D4 divider [48, 275.3, 328, 0.7] fill #1A2333 width fill
    T6 text [76, 295.3, 267.3, 12] TS4 12.5sp w500? #94A3B8
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13`, `fontWeight: 700` (used by T2, T3)
    -   `TS2`: `fontSize: 12`, `fontWeight: 700` (used by T4, T5)
    -   `TS3`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS4`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T6)
-   **Palette** (role: color):
    -   `C1` canvas: `#090D16`
    -   `C2` surface-1: `#111827`
    -   `C3` surface-2: `#1E293B`
    -   `C4` accent: `#0284C7`
    -   `C5` text-primary: `#F8FAFC`
    -   `C6` text-secondary: `#94A3B8`
    -   `C7` divider: `#334155`
    -   `C8` divider: `#1A2333`
    -   `C9` accent: `#38BDF8`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x340dp`), changed region
        `[18, 28, 383.3, 80]`
    -   T2 text color `#38BDF8` → `#10B981` at `[305.3, 28, 50, 10.7]`
    -   T2 text resized `89.33x10` → `50x10.67` at `[305.3, 28, 50, 10.7]`
    -   new text appeared `#10B981` at `[360, 28.7, 41.3, 10]`
    -   S1 surface fill `#0284C7` → `#1E293B` at `[18, 60, 120, 48]`
    -   S2 surface fill `#1E293B` → `#059669` at `[150, 60, 120, 48]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
