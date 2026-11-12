# 4x4 Sequencer & BPM Preset Matrix (`d2c_28`)

-   **Viewport**: `400x360dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 200 84
tap 153 148
capture step_1.png
tap 325 84
tap 247 148
capture holdout.png
```

## Measured Mock Calibration (`400x360dp` @ `1.50x` density, `600x540px`)

-   **Frame**: `400x360dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#09090B`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 360] | VStack pad 28/18/48/18 gaps 18,12,12,12 align stretch
  G1 group [18.7, 27.3, 362.7, 14.7] width fill | HStack gap 109.3 align start justify space-between
    T1 text [18.7, 27.3, 140.7, 14.7] TS4 17sp w700 #FAFAFA
    T2 text [268.7, 28.7, 112.7, 10] TS1 13sp w700 #EC4899
  G2 group [18, 60, 364, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [18, 60, 114, 48] fill #DB2777 radius 10.3 | single child pad 20/32/18/33.3 align-x center align-y center
      T3 text [51.3, 79.3, 48, 10.7] TS2 14sp w700 #FFFFFF align center
    S2 surface [143.3, 60, 114, 48] fill #27272A radius 10.3 | single child pad 20/29.3/18/28 align-x center align-y center
      T4 text [172, 79.3, 56, 10.7] TS2 14sp w700 #FFFFFF align center
    S3 surface [268, 60, 114, 48] fill #27272A radius 10.3 | single child pad 20/28/18/29.3 align-x center align-y center
      T5 text [297.3, 79.3, 56, 10.7] TS2 14sp w700 #FFFFFF align center
  G3 group [18, 120, 364, 56] width fill | HStack gap 10.7 align stretch
    S4 surface [18, 120, 83.3, 56] fill #06B6D4 radius 10.3 | single child pad 24/24/22/22.7 align-x center align-y center
      T6 text [40.7, 144, 36.7, 10] TS1 13sp w700 #09090B align center
    R1 repeat x3 horizontal pitch 93.3 [112, 120, 270, 56]
      S5 surface [112, 120, 82.7, 56] fill #27272A radius 10.3 | single child pad 24/22/22/22 align-x center align-y center
        T7 text [134, 144, 38.7, 10] TS1 13sp w700 #E4E4E7 align center
  G4 group [18, 188, 364, 56] width fill | HStack gap 10.7 align stretch
    S6 surface [18, 188, 83.3, 56] fill #27272A radius 10.3 | single child pad 24/26/22.7/24 align-x start align-y center
      T8 text [42, 212, 33.3, 9.3] TS1 13sp w700 #E4E4E7
    S7 surface [112, 188, 82.7, 56] fill #A855F7 radius 10.3 | single child pad 24/24/22.7/24 align-x center align-y center
      T9 text [135.3, 212, 35.3, 9.3] TS1 13sp w700 #FFFFFF align center
    S8 surface [205.3, 188, 82.7, 56] fill #27272A radius 10.3 | single child pad 24/24/22/24 align-x center align-y center
      T10 text [229.3, 212, 35.3, 10] TS1 13sp w700 #E4E4E7 align center
    S9 surface [299.3, 188, 82.7, 56] fill #A855F7 radius 10.3 | single child pad 24/24/22.7/24 align-x center align-y center
      T11 text [322.7, 212, 35.3, 9.3] TS1 13sp w700 #FFFFFF align center
  S10 surface [18, 256, 364, 56] fill #18181B radius 12.5 width fill | HStack pad 24/16/22/16 gaps 5.3,104.7 align stretch spacer-before [2]
    T12 text [34.7, 280, 77.3, 9.3] TS3 13sp w500? #A1A1AA height fill
    T13 text [117.3, 280, 62.7, 10] TS3 13sp w500? #A1A1AA height fill
    T14 text [284.7, 279.3, 81.3, 10.7] TS2 14sp w700 #34D399 height fill
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13`, `fontWeight: 700` (used by T2, T6, T7, T8, T9,
        T10, T11)
    -   `TS2`: `fontSize: 14`, `fontWeight: 700` (used by T3, T4, T5, T14)
    -   `TS3`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T12, T13)
    -   `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
-   **Palette** (role: color):
    -   `C1` canvas: `#09090B`
    -   `C2` surface-1: `#27272A`
    -   `C3` surface-2: `#18181B`
    -   `C4` accent: `#A855F7`
    -   `C5` accent: `#DB2777`
    -   `C6` accent: `#06B6D4`
    -   `C7` text-primary: `#FAFAFA`
    -   `C8` text-secondary: `#A1A1AA`
    -   `C9` accent: `#EC4899`
    -   `C10` text-4: `#E4E4E7`
    -   `C11` accent: `#34D399`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`400x360dp`), changed region
        `[18, 28.7, 315.3, 147.3]`
    -   T2 text resized `112.67x10` → `119.33x10` at `[262, 28.7, 119.3, 10]`
    -   S1 surface fill `#DB2777` → `#27272A` at `[18, 60, 114, 48]`
    -   S2 surface fill `#27272A` → `#DB2777` at `[143.3, 60, 114, 48]`
    -   S5 surface fill `#27272A` → `#06B6D4` at `[112, 120, 82.7, 56]`
    -   T7 text color `#E4E4E7` → `#09090B` at `[134, 144, 38.7, 10]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
    -   `A4`: S4 looks like a button or chip (rounded surface with one text
        label)
    -   `A5`: S5 looks like a button or chip (rounded surface with one text
        label)
    -   `A6`: S7 looks like a button or chip (rounded surface with one text
        label)
    -   `A7`: S8 looks like a button or chip (rounded surface with one text
        label)
    -   `A8`: S9 looks like a button or chip (rounded surface with one text
        label)
