# Airline Cabin Fare Matrix (`d2c_18`)

-   **Viewport**: `420x360dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 210 84
capture step_1.png
tap 342 84
capture holdout.png
```

## Measured Mock Calibration (`420x360dp` @ `1.50x` density, `630x540px`)

-   **Frame**: `420x360dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#0B1120`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 420, 360] | VStack pad 28/18/18/18 gaps 18.7,12,8,8,14 align stretch
  G1 group [18.7, 28, 383.3, 13.3] width fill | HStack gap 120 align start justify space-between
    T1 text [18.7, 28, 206.7, 13.3] TS4 17sp w700 #F8FAFC
    T2 text [346, 28.7, 56, 10] TS5 13sp w700 #38BDF8
  G2 group [18, 60, 384, 48] width fill | HStack gap 12 align stretch
    S1 surface [18, 60, 120, 48] fill #0284C7 radius 10.3 | single child pad 20/32/16/32 align-x center align-y end
      T3 text [49.3, 79.3, 57.3, 13.3] TS1 14sp w700 #FFFFFF align center
    S2 surface [150, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 18.7/28/18/29.3 align-x center align-y center
      T4 text [179.3, 78.7, 62, 11.3] TS1 14sp w700 #FFFFFF align center
    S3 surface [282, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 18.7/38/18/38 align-x center align-y center
      T5 text [320, 78.7, 44, 11.3] TS1 14sp w700 #FFFFFF align center
  S4 surface [18, 120, 384, 46] fill #1E293B radius 10.3 width fill | HStack pad 17.3/14.7/14/14.7 gap 164 align stretch justify space-between
    T6 text [32.7, 138, 112, 14] TS2 14sp w400? #CBD5E1 height fill
    T7 text [309.3, 137.3, 78, 14.7] TS1 14sp w700 #F8FAFC height fill
  S5 surface [18, 174, 384, 46] fill #1E293B radius 10.3 width fill | HStack pad 18/14.7/14/14.7 gaps 150,4.7 align start spacer-before [1]
    T8 text [32.7, 192, 124, 14] TS2 14sp w400? #CBD5E1
    T9 text [306.7, 192, 20, 11.3] TS6 5.5sp w700? #34D399
    T10 text [331.3, 192, 56, 11.3] TS1 14sp w700 #34D399
  S6 surface [18, 228, 384, 46] fill #1E293B radius 10.3 width fill | HStack pad 16/14/14/14.7 gap 194 align stretch justify space-between
    T11 text [32.7, 246, 104, 14] TS2 14sp w400? #CBD5E1
    T12 text [330.7, 244.7, 57.3, 14] TS1 14sp w700 #FBBF24
  S7 surface [18, 288, 384, 54] fill #172554 radius 12.5 width fill | HStack pad 17.3/16/16/16 gap 180 align center justify space-between
    T13 text [34.7, 310.7, 121.3, 10.7] TS1 14sp w700 #93C5FD
    T14 text [336, 305.3, 49.3, 21.3] TS3 22.5sp w500 #FFFFFF
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 14`, `fontWeight: 700` (used by T3, T4, T5, T7, T10,
        T12, T13)
    -   `TS2`: `fontSize: 14`, `fontWeight: 400` (weight uncertain: confirm
        against the spec) (used by T6, T8, T11)
    -   `TS3`: `fontSize: 22.5`, `fontWeight: 500` (used by T14)
    -   `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS5`: `fontSize: 13`, `fontWeight: 700` (used by T2)
    -   `TS6`: `fontSize: 5.5`, `fontWeight: 700` (weight uncertain: confirm
        against the spec) (used by T9)
-   **Palette** (role: color):
    -   `C1` canvas: `#0B1120`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#172554`
    -   `C4` accent: `#0284C7`
    -   `C5` text-primary: `#F8FAFC`
    -   `C6` text-secondary: `#CBD5E1`
    -   `C7` accent: `#93C5FD`
    -   `C8` accent: `#34D399`
    -   `C9` accent: `#38BDF8`
    -   `C10` accent: `#FBBF24`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x360dp`), changed region
        `[18, 28.7, 370, 299.3]`
    -   S1 surface fill `#0284C7` → `#1E293B` at `[18, 60, 120, 48]`
    -   S2 surface fill `#1E293B` → `#0284C7` at `[150, 60, 120, 48]`
    -   T7 text resized `78x14.67` → `86x14.67` at `[301.3, 137.3, 86, 14.7]`
    -   T9 text resized `20x11.33` → `115.33x14` at `[272, 192, 115.3, 14]`
    -   T10 text disappeared `#34D399` at `[331.3, 192, 56, 11.3]`
    -   T12 text resized `57.33x14` → `76x11.33` at `[311.3, 246, 76, 11.3]`
    -   T14 text resized `49.33x21.33` → `67.33x22.67` at
        `[318, 305.3, 67.3, 22.7]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
