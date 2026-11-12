# SVG Harmonic Oscillator Phase Card (`d2c_24`)

-   **Viewport**: `400x360dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 200 84
capture step_1.png
tap 325 84
capture holdout.png
```

## Measured Mock Calibration (`400x360dp` @ `1.50x` density, `600x540px`)

-   **Frame**: `400x360dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#0F172A`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 360] | VStack pad 28/18/18/18 gaps 19.3,12 align stretch
  G1 group [18.7, 27.3, 363.3, 13.3] width fill | HStack gaps 96.7,4.7,4.7 align center spacer-before [1]
    T1 text [18.7, 27.3, 172.7, 13.3] TS3 17sp w700 #F8FAFC
    T2 text [288, 28.7, 6, 12] TS2 17sp w500 #A78BFA
    T3 text [298.7, 28.7, 66, 11.3] TS4 13sp w700 #A78BFA
    T4 text [369.3, 30.7, 12.7, 8] TS6 10.5sp w700 #A78BFA
  G2 group [18, 60, 364, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [18, 60, 114, 48] fill #7C3AED radius 10.3 | single child pad 20/26/16/26 align-x center align-y end
      T5 text [44, 79.3, 62, 12.7] TS1 12.5sp w700 #FFFFFF align center
    S2 surface [143.3, 60, 114, 48] fill #1E293B radius 10.3 | single child pad 20/16/16/16 align-x center align-y end
      T6 text [159.3, 79.3, 81.3, 12.7] TS1 12.5sp w700 #FFFFFF align center
    S3 surface [268, 60, 114, 48] fill #1E293B radius 10.3 | single child pad 20/36/18/36 align-x center align-y center
      T7 text [304.7, 79.3, 40.7, 10.7] TS5 12sp w700 #FFFFFF align center
  S4 surface [18, 120, 364, 222] fill #1E293B radius 14.8 width fill | VStack pad 96/24/12/28 gaps 0,100 align mixed
    D1 divider [46, 215.3, 312, 1.3] fill #475569 width fill
    D2 divider [46.7, 216.7, 310.7, 0.7] fill #293447 width fill
    T8 text [104.7, 317.3, 190.7, 12] TS1 12.5sp w700 #CBD5E1
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 12.5`, `fontWeight: 700` (used by T5, T6, T8)
    -   `TS2`: `fontSize: 17`, `fontWeight: 500` (used by T2)
    -   `TS3`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS4`: `fontSize: 13`, `fontWeight: 700` (used by T3)
    -   `TS5`: `fontSize: 12`, `fontWeight: 700` (used by T7)
    -   `TS6`: `fontSize: 10.5`, `fontWeight: 700` (used by T4)
-   **Palette** (role: color):
    -   `C1` canvas: `#0F172A`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#7C3AED`
    -   `C4` text-primary: `#F8FAFC`
    -   `C5` divider: `#475569`
    -   `C6` text-secondary: `#CBD5E1`
    -   `C7` divider: `#293447`
    -   `C8` accent: `#A78BFA`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`400x360dp`), changed region
        `[18, 28.7, 364, 300.7]`
    -   T2 text moved `288,28.67` → `282.67,28.67` at `[282.7, 28.7, 6, 12]`
    -   T3 text moved `298.67,28.67` → `293.33,28.67` at
        `[293.3, 28.7, 66, 11.3]`
    -   T4 text resized `12.67x8` → `18x10` at `[364, 28.7, 18, 10]`
    -   S1 surface fill `#7C3AED` → `#1E293B` at `[18, 60, 114, 48]`
    -   S2 surface fill `#1E293B` → `#7C3AED` at `[143.3, 60, 114, 48]`
    -   T8 text resized `190.67x12` → `150.67x12` at `[125.3, 317.3, 150.7, 12]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: T2 is a single glyph: verify it is text and not a small icon
    -   `A2`: T4 is a single glyph: verify it is text and not a small icon
    -   `A3`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A4`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A5`: S3 looks like a button or chip (rounded surface with one text
        label)
