# Kubernetes Namespace Quota Matrix (`d2c_17`)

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
    canvas `#0F172A`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 420, 340] | VStack pad 28/18/18/18 gaps 18,12 align stretch
  G1 group [18.7, 27.3, 383.3, 14.7] width fill | HStack gaps 70.7,4.7 align start spacer-before [1]
    T1 text [18.7, 27.3, 192.7, 14.7] TS3 17sp w700 #F8FAFC
    T2 text [282, 28.7, 59.3, 10] TS2 13sp w700 #34D399
    T3 text [346, 28.7, 56, 9.3] TS2 13sp w700 #34D399
  G2 group [18, 60, 384, 48] width fill | HStack gap 12 align stretch
    S1 surface [18, 60, 120, 48] fill #4F46E5 radius 10.3 | single child pad 20/36/18/37.3 align-x center align-y center
      T4 text [55.3, 80, 46.7, 10] TS1 13.5sp w700 #FFFFFF align center
    S2 surface [150, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 20/34.7/18/36 align-x center align-y center
      T5 text [185.3, 80, 50, 10] TS1 13.5sp w700 #FFFFFF align center
    S3 surface [282, 60, 120, 48] fill #1E293B radius 10.3 | single child pad 18.7/32/16/32 align-x center align-y end
      T6 text [314, 78.7, 56, 14] TS4 14sp w700 #FFFFFF align center
  S4 surface [18, 120, 384, 202] fill #1E293B radius 12.5 width fill | VStack pad 20/14/14/14 gaps 9.3,33.3,7.3,33.3,9.3 align start
    G3 group [32, 139.3, 356, 10.7] width fill | HStack gap 246 align stretch justify space-between
      T7 text [32, 139.3, 70, 10] TS1 13.5sp w700 #E2E8F0
      T8 text [348, 139.3, 40, 10.7] TS2 13sp w700 #38BDF8
    S5 surface [32, 159.3, 240, 14] fill #38BDF8 radius 7 (full)
    G4 group [32.7, 206.7, 355.3, 12.7] width fill | HStack gap 196 align start justify space-between
      T9 text [32.7, 206.7, 84, 12.7] TS1 13.5sp w700 #E2E8F0
      T10 text [313.3, 206.7, 74.7, 10.7] TS2 13sp w700 #A78BFA
    S6 surface [32, 226.7, 210, 14] fill #8B5CF6 radius 7 (full)
    G5 group [32.7, 274, 355.3, 10.7] width fill | HStack gap 204 align stretch justify space-between
      T11 text [32.7, 274, 110.7, 10] TS1 13.5sp w700 #E2E8F0
      T12 text [348, 274, 40, 10.7] TS2 13sp w700 #34D399
    S7 surface [32, 294, 280, 14] fill #10B981 radius 7 (full)
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13.5`, `fontWeight: 700` (used by T4, T5, T7, T9, T11)
    -   `TS2`: `fontSize: 13`, `fontWeight: 700` (used by T2, T3, T8, T10, T12)
    -   `TS3`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS4`: `fontSize: 14`, `fontWeight: 700` (used by T6)
-   **Palette** (role: color):
    -   `C1` canvas: `#0F172A`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#4F46E5`
    -   `C4` accent: `#10B981`
    -   `C5` text-primary: `#38BDF8`
    -   `C6` accent: `#8B5CF6`
    -   `C7` text-secondary: `#F8FAFC`
    -   `C8` text-3: `#E2E8F0`
    -   `C9` accent: `#34D399`
    -   `C10` accent: `#A78BFA`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x340dp`), changed region
        `[18, 28.7, 384, 279.3]`
    -   T2 text moved `282,28.67` → `280,28.67` at `[280, 28.7, 58.7, 10]`
    -   T3 text resized `56x9.33` → `58x10` at `[343.3, 28.7, 58, 10]`
    -   S1 surface fill `#4F46E5` → `#1E293B` at `[18, 60, 120, 48]`
    -   S2 surface fill `#1E293B` → `#4F46E5` at `[150, 60, 120, 48]`
    -   S5 surface resized `240x14` → `170x14` at `[32, 159.3, 170, 14]`
    -   S6 surface resized `210x14` → `260x14` at `[32, 226.7, 260, 14]`
    -   T12 text resized `40x10.67` → `32.67x10.67` at
        `[355.3, 274, 32.7, 10.7]`
    -   S7 surface resized `280x14` → `140x14` at `[32, 294, 140, 14]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
