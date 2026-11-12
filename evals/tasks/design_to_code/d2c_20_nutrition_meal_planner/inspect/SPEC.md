# Macro Meal Day Switcher (`d2c_20`)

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
    canvas `#111827`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 360] | VStack pad 28/18/28/18 gaps 18,12,12,8,8 align stretch justify center
  G1 group [18, 27.3, 363.3, 14.7] width fill | HStack gap 106.7 align stretch justify space-between
    T1 text [18, 27.3, 182.7, 13.3] TS4 17sp w700 #F9FAFB
    T2 text [307.3, 27.3, 74, 14.7] TS5 16sp w700 #34D399
  G2 group [18, 60, 364, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [18, 60, 114, 48] fill #059669 radius 10.3 | single child pad 18.7/32/16/30.7 align-x center align-y end
      T3 text [48.7, 78.7, 52, 14] TS1 14sp w700 #FFFFFF align center
    S2 surface [143.3, 60, 114, 48] fill #1F2937 radius 10.3 | single child pad 20/30/16/30 align-x center align-y end
      T4 text [173.3, 79.3, 54, 13.3] TS6 13sp w700 #FFFFFF align center
    S3 surface [268, 60, 114, 48] fill #1F2937 radius 10.3 | single child pad 18.7/36/18/36 align-x center align-y center
      T5 text [304, 78.7, 42.7, 11.3] TS1 14sp w700 #FFFFFF align center
  G3 group [18, 120, 364, 16] width fill | HStack gap 4 align stretch
    S4 surface [18, 120, 120, 16] fill #06B6D4 radius 6.4
    S5 surface [142, 120, 168, 16] fill #F59E0B radius 6.4
    S6 surface [314, 120, 68, 16] fill #F43F5E radius 6.4
  S7 surface [18, 148, 364, 56] fill #1F2937 radius 10.3 width fill | HStack pad 22/14.7/20/14.7 gaps 175.3,4.7 align start spacer-before [1]
    T6 text [32.7, 170, 90, 14.7] TS3 13.5sp w700 #F9FAFB
    T7 text [298, 171.3, 39.3, 13.3] TS1 14sp w700 #22D3EE
    T8 text [342, 171.3, 25.3, 10.7] TS2 14sp w400? #22D3EE
  S8 surface [18, 212, 364, 56] fill #1F2937 radius 10.3 width fill | HStack pad 22/14.7/20/14.7 gaps 118,4.7 align start spacer-before [1]
    T9 text [32.7, 234, 146.7, 14.7] TS1 14sp w700 #F9FAFB
    T10 text [297.3, 235.3, 40, 13.3] TS1 14sp w700 #FBBF24
    T11 text [342, 235.3, 25.3, 10.7] TS2 14sp w400? #FBBF24
  S9 surface [18, 276, 364, 56] fill #1F2937 radius 10.3 width fill | HStack pad 22/14.7/20/14.7 gap 154 align stretch justify space-between
    T12 text [32.7, 298, 118.7, 14.7] TS3 13.5sp w700 #F9FAFB height fill
    T13 text [305.3, 299.3, 62, 13.3] TS1 14sp w700 #FB7185 height fill
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T3, T5, T7, T9, T10,
        T13)
    -   `TS2`: `fontSize: 14`, `fontWeight: 400` (weight uncertain: confirm
        against the spec) (used by T8, T11)
    -   `TS3`: `fontSize: 13.5`, `fontWeight: 700` (used by T6, T12)
    -   `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS5`: `fontSize: 16`, `fontWeight: 700` (used by T2)
    -   `TS6`: `fontSize: 13`, `fontWeight: 700` (used by T4)
-   **Palette** (role: color):
    -   `C1` canvas: `#111827`
    -   `C2` surface-1: `#1F2937`
    -   `C3` accent: `#059669`
    -   `C4` accent: `#F59E0B`
    -   `C5` accent: `#06B6D4`
    -   `C6` accent: `#F43F5E`
    -   `C7` text-primary: `#F9FAFB`
    -   `C8` accent: `#34D399`
    -   `C9` accent: `#22D3EE`
    -   `C10` accent: `#FBBF24`
    -   `C11` accent: `#FB7185`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`400x360dp`), changed region
        `[18, 27.3, 339.3, 282.7]`
    -   T2 text resized `74x14.67` → `74x12.67` at `[307.3, 27.3, 74, 12.7]`
    -   S1 surface fill `#059669` → `#1F2937` at `[18, 60, 114, 48]`
    -   S2 surface fill `#1F2937` → `#0284C7` at `[143.3, 60, 114, 48]`
    -   S4 surface resized `120x16` → `150x16` at `[18, 120, 150, 16]`
    -   S5 surface resized `168x16` → `110x16` at `[172, 120, 110, 16]`
    -   S6 surface resized `68x16` → `96x16` at `[286, 120, 96, 16]`
    -   T7 text resized `39.33x13.33` → `69.33x13.33` at
        `[298, 171.3, 69.3, 13.3]`
    -   T8 text disappeared `#22D3EE` at `[342, 171.3, 25.3, 10.7]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
