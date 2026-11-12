# Multi-Step Cart Quantity & Promo Card (`d2c_26`)

-   **Viewport**: `400x360dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 356 92
tap 106 160
capture step_1.png
tap 294 160
capture holdout.png
```

## Measured Mock Calibration (`400x360dp` @ `1.50x` density, `600x540px`)

-   **Frame**: `400x360dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#0F172A`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 360] | VStack pad 28/18/36/18 gaps 19.3,12,30,30,31.3 align center
  G1 group [18.7, 27.3, 362.7, 13.3] width fill | HStack gap 164 align stretch justify space-between
    T1 text [18.7, 27.3, 140.7, 13.3] TS4 17sp w700 #F8FAFC
    T2 text [324, 28, 57.3, 12.7] TS1 13sp w700 #38BDF8
  S1 surface [18, 60, 364, 64] fill #1E293B radius 12.5 width fill | HStack pad 8/8/8/14 gaps 86.7,9.3,10.7 align mixed spacer-before [1]
    G2 group [32, 77.3, 134, 33.3] | VStack gap 10 align start
      T3 text [32, 77.3, 134, 12] TS7 15sp w700 #FFFFFF
      G3 group [32.7, 99.3, 106.7, 11.3] | HStack gap 4 align start
        T4 text [32.7, 99.3, 60.7, 11.3] TS2 12.5sp w500? #94A3B8
        T5 text [97.3, 100, 42, 9.3] TS2 12.5sp w500? #94A3B8
    S2 surface [252.7, 68, 48, 48] fill #334155 radius 8.7
    T6 text [310, 87.3, 5.3, 11.3] TS6 16sp w700 #F8FAFC
    S3 surface [326, 68, 48, 48] fill #2563EB radius 8.7 | single child pad 20/20/18/20 align-x center align-y end
      T7 text [345.3, 88.7, 9.3, 9.3] TS1 13sp w700 #FFFFFF align center
  G4 group [18, 136, 364, 48] width fill | HStack gap 12 align stretch
    S4 surface [18, 136, 176, 48] fill #1E293B radius 10.3 | single child pad 18.7/44/16/44 align-x center align-y end
      T8 text [61.3, 154.7, 88, 13.3] TS1 13sp w700 #FFFFFF align center
    S5 surface [206, 136, 176, 48] fill #1E293B radius 10.3 | single child pad 18.7/48/16/49.3 align-x center align-y end
      T9 text [255.3, 154.7, 78, 13.3] TS9 11.5sp w700 #FFFFFF align center
  G5 group [32.7, 214, 335.3, 12] | HStack gap 260 align start justify space-between
    T10 text [32.7, 214.7, 46.7, 10] TS2 12.5sp w500? #94A3B8
    T11 text [339.3, 214, 28.7, 12] TS1 13sp w700 #E2E8F0
  G6 group [32.7, 256, 335.3, 13.3] | HStack gap 180 align stretch justify space-between
    T12 text [32.7, 256.7, 103.3, 12.7] TS2 12.5sp w500? #94A3B8
    T13 text [315.3, 256, 52.7, 12] TS8 12sp w700 #CBD5E1
  G7 group [32, 300.7, 334.7, 22.7] | HStack gap 197.3 align center justify space-between
    T14 text [32, 305.3, 83.3, 12.7] TS5 16sp w500 #F8FAFC
    T15 text [312.7, 300.7, 54, 22.7] TS3 24.5sp w700 #34D399
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13`, `fontWeight: 700` (used by T2, T7, T8, T11)
    -   `TS2`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T4, T5, T10, T12)
    -   `TS3`: `fontSize: 24.5`, `fontWeight: 700` (used by T15)
    -   `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS5`: `fontSize: 16`, `fontWeight: 500` (used by T14)
    -   `TS6`: `fontSize: 16`, `fontWeight: 700` (used by T6)
    -   `TS7`: `fontSize: 15`, `fontWeight: 700` (used by T3)
    -   `TS8`: `fontSize: 12`, `fontWeight: 700` (used by T13)
    -   `TS9`: `fontSize: 11.5`, `fontWeight: 700` (used by T9)
-   **Palette** (role: color):
    -   `C1` canvas: `#0F172A`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#2563EB`
    -   `C4` surface-2: `#334155`
    -   `C5` text-primary: `#F8FAFC`
    -   `C6` text-secondary: `#94A3B8`
    -   `C7` accent: `#38BDF8`
    -   `C8` accent: `#34D399`
    -   `C9` text-5: `#CBD5E1`
    -   `C10` text-6: `#E2E8F0`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`400x360dp`), changed region
        `[18, 28.7, 350, 292.7]`
    -   T6 text resized `5.33x11.33` → `8x12` at `[309.3, 86.7, 8, 12]`
    -   S4 surface fill `#1E293B` → `#059669` at `[18, 136, 176, 48]`
    -   T13 text color `#CBD5E1` → `#34D399` at `[308, 256, 60, 12]`
    -   T13 text resized `52.67x12` → `60x12` at `[308, 256, 60, 12]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: T6 is a single glyph: verify it is text and not a small icon
    -   `A2`: S3 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: T7 is a single glyph: verify it is text and not a small icon
    -   `A4`: S4 looks like a button or chip (rounded surface with one text
        label)
    -   `A5`: S5 looks like a button or chip (rounded surface with one text
        label)
