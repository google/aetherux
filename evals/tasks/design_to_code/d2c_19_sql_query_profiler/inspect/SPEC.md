# SQL Execution Plan Flame-Bar Card (`d2c_19`)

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
    canvas `#09090B`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 420, 340] | VStack pad 28/18/18/18 gaps 19.3,12 align stretch
  G1 group [18.7, 27.3, 382.7, 13.3] width fill | HStack gaps 5.3,98.7 align stretch spacer-before [2]
    T1 text [18.7, 27.3, 152.7, 12.7] TS3 17sp w700 #FAFAFA
    T2 text [176.7, 27.3, 63.3, 13.3] TS3 17sp w700 #FAFAFA
    T3 text [338.7, 28, 62.7, 12] TS6 15sp w700 #F87171
  G2 group [18, 60, 384, 48] width fill | HStack gap 12 align stretch
    S1 surface [18, 60, 120, 48] fill #DC2626 radius 10.3 | single child pad 20/33.3/16/32 align-x center align-y end
      T4 text [50.7, 80, 54, 12] TS7 13sp w700 #FFFFFF align center
    S2 surface [150, 60, 120, 48] fill #27272A radius 10.3 | single child pad 20/29.3/18/30 align-x center align-y center
      T5 text [180, 79.3, 60.7, 10.7] TS1 13.5sp w700 #FFFFFF align center
    S3 surface [282, 60, 120, 48] fill #27272A radius 10.3 | single child pad 20/22.7/16/24 align-x center align-y end
      T6 text [305.3, 79.3, 74, 12.7] TS1 13.5sp w700 #FFFFFF align center
  S4 surface [18, 120, 384, 202] fill #18181B radius 12.5 width fill | VStack pad 18.7/14/14/14 gaps 8,30,8,29.3,8 align stretch
    G3 group [32.7, 138.7, 354.7, 12.7] width fill | HStack gap 116 align start justify space-between
      T7 text [32.7, 138.7, 184, 12.7] TS1 13.5sp w700 #E4E4E7
      T8 text [332.7, 139.3, 54.7, 8.7] TS2 12.5sp w700 #A1A1AA
    G4 group [32, 159.3, 356, 16] width fill | ZStack (overlap) align mixed
      S5 surface [32, 159.3, 330, 16] fill #EF4444 radius 8 (full)
      S6 surface [357.3, 159.3, 30.7, 16] fill #27272A radii 0/8/8/0 | single child pad 0/26/0/0 align-x start align-y end
        T9 text [357.3, 160, 4.7, 14.7] TS5 20.5sp w700 #EF4444
    G5 group [32.7, 205.3, 354.7, 12.7] width fill | HStack gap 128 align stretch justify space-between
      T10 text [32.7, 205.3, 167.3, 12.7] TS1 13.5sp w700 #E4E4E7
      T11 text [327.3, 205.3, 60, 12] TS2 12.5sp w700 #A1A1AA
    G6 group [32, 226, 356, 16] width fill | ZStack (overlap) align mixed
      S7 surface [32, 226, 210, 16] fill #F59E0B radius 8 (full) | single child pad 0/0/0/204 align-x end align-y start
        T12 text [235.3, 226, 6.7, 16] TS4 22.5sp w700 #F59E0B align end
      S8 surface [237.3, 226, 150.7, 16] fill #27272A radii 0/8/8/0
    G7 group [32.7, 271.3, 354.7, 12.7] width fill | HStack gap 134 align stretch justify space-between
      T13 text [32.7, 271.3, 140, 12.7] TS8 12sp w700 #E4E4E7
      T14 text [306.7, 271.3, 80.7, 12] TS2 12.5sp w700 #34D399
    G8 group [32, 292, 356, 16] width fill | ZStack (overlap) align mixed
      S9 surface [32, 292, 92, 16] fill #10B981 radius 8 (full)
      S10 surface [120, 292, 268, 16] fill #27272A radii 0/8/8/0
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13.5`, `fontWeight: 700` (used by T5, T6, T7, T10)
    -   `TS2`: `fontSize: 12.5`, `fontWeight: 700` (used by T8, T11, T14)
    -   `TS3`: `fontSize: 17`, `fontWeight: 700` (used by T1, T2)
    -   `TS4`: `fontSize: 22.5`, `fontWeight: 700` (used by T12)
    -   `TS5`: `fontSize: 20.5`, `fontWeight: 700` (used by T9)
    -   `TS6`: `fontSize: 15`, `fontWeight: 700` (used by T3)
    -   `TS7`: `fontSize: 13`, `fontWeight: 700` (used by T4)
    -   `TS8`: `fontSize: 12`, `fontWeight: 700` (used by T13)
-   **Palette** (role: color):
    -   `C1` canvas: `#09090B`
    -   `C2` surface-1: `#18181B`
    -   `C3` surface-2: `#27272A`
    -   `C4` accent: `#DC2626`
    -   `C5` text-primary: `#EF4444`
    -   `C6` accent: `#F59E0B`
    -   `C7` accent: `#10B981`
    -   `C8` text-3: `#E4E4E7`
    -   `C9` text-4: `#FAFAFA`
    -   `C10` text-5: `#A1A1AA`
    -   `C11` accent: `#34D399`
    -   `C12` accent: `#F87171`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`420x340dp`), changed region
        `[18, 28, 383.3, 280]`
    -   T3 text color `#F87171` → `#FBBF24` at `[347.3, 28, 54, 12]`
    -   T3 text resized `62.67x12` → `54x12` at `[347.3, 28, 54, 12]`
    -   S1 surface fill `#DC2626` → `#27272A` at `[18, 60, 120, 48]`
    -   S2 surface fill `#27272A` → `#D97706` at `[150, 60, 120, 48]`
    -   T8 text resized `54.67x8.67` → `50.67x9.33` at
        `[336.7, 138.7, 50.7, 9.3]`
    -   new surface appeared `#EF4444` at `[32, 159.3, 140, 16]`
    -   S5 surface fill `#EF4444` → `#27272A` at `[167.3, 159.3, 220.7, 16]`
    -   S5 surface resized `330x16` → `220.67x16` at `[167.3, 159.3, 220.7, 16]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
    -   `A4`: children of G4 overlap; use a ZStack / absolute positioning or
        verify grouping
    -   `A5`: S6 looks like a button or chip (rounded surface with one text
        label)
    -   `A6`: T9 is a single glyph: verify it is text and not a small icon
    -   `A7`: children of G6 overlap; use a ZStack / absolute positioning or
        verify grouping
    -   `A8`: S7 looks like a button or chip (rounded surface with one text
        label)
    -   `A9`: T12 is a single glyph: verify it is text and not a small icon
    -   `A10`: children of G8 overlap; use a ZStack / absolute positioning or
        verify grouping
