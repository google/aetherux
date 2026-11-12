# Multi-Zone HVAC Schedule Matrix (`d2c_27`)

-   **Viewport**: `400x360dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
tap 200 84
tap 200 300
capture step_1.png
tap 325 84
capture holdout.png
```

## Measured Mock Calibration (`400x360dp` @ `1.50x` density, `600x540px`)

-   **Frame**: `400x360dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#090D16`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 360] | VStack pad 28/18/34/18 gaps 19.3,12,12 align stretch
  G1 group [18.7, 27.3, 362.7, 13.3] width fill | HStack gap 108 align start justify space-between
    T1 text [18.7, 27.3, 157.3, 13.3] TS5 17sp w700 #F8FAFC
    T2 text [284, 28.7, 97.3, 10] TS7 13sp w700 #38BDF8
  G2 group [18, 60, 364, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [18, 60, 114, 48] fill #2563EB radius 10.3 | single child pad 18.7/30.7/16/32 align-x center align-y end
      T3 text [49.3, 78.7, 52, 14] TS6 13.5sp w700 #FFFFFF align center
    S2 surface [143.3, 60, 114, 48] fill #1E293B radius 10.3 | single child pad 18.7/42/18/42 align-x center align-y center
      T4 text [185.3, 78.7, 30, 11.3] TS2 14sp w700 #FFFFFF align center
    S3 surface [268, 60, 114, 48] fill #1E293B radius 10.3 | single child pad 18.7/36/18/36 align-x center align-y center
      T5 text [304.7, 78.7, 41.3, 11.3] TS2 14sp w700 #FFFFFF align center
  S4 surface [18, 120, 364, 142] fill #1E293B radius 14 width fill | VStack pad 37.3/18/44/18.7 gaps 3.3,6.7 align mixed
    T6 text [36.7, 157.3, 132, 12] TS1 12.5sp w700 #94A3B8
    G3 group [287.3, 172.7, 76.7, 12] | HStack gap 4 align start
      T7 text [287.3, 172.7, 48.7, 12] TS1 12.5sp w700 #38BDF8
      T8 text [340.7, 172.7, 23.3, 10] TS3 13sp w500? #38BDF8
    G4 group [36.7, 191.3, 326.7, 27.3] width fill | HStack gap 166 align center justify space-between
      T9 text [36.7, 191.3, 78, 27.3] TS4 37.5sp w700 #FFFFFF
      T10 text [280.7, 199.3, 82.7, 10.7] TS3 13sp w500? #CBD5E1
  S5 surface [18, 274, 364, 52] fill #334155 radius 12.5 width fill | single child pad 20/94.7/17.3/96 align-x center align-y end
    T11 text [113.3, 294, 174, 14.7] TS1 12.5sp w700 #FFFFFF align center
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 12.5`, `fontWeight: 700` (used by T6, T7, T11)
    -   `TS2`: `fontSize: 14`, `fontWeight: 700` (used by T4, T5)
    -   `TS3`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T8, T10)
    -   `TS4`: `fontSize: 37.5`, `fontWeight: 700` (used by T9)
    -   `TS5`: `fontSize: 17`, `fontWeight: 700` (used by T1)
    -   `TS6`: `fontSize: 13.5`, `fontWeight: 700` (used by T3)
    -   `TS7`: `fontSize: 13`, `fontWeight: 700` (used by T2)
-   **Palette** (role: color):
    -   `C1` canvas: `#090D16`
    -   `C2` surface-1: `#1E293B`
    -   `C3` surface-2: `#334155`
    -   `C4` accent: `#2563EB`
    -   `C5` text-primary: `#F8FAFC`
    -   `C6` accent: `#38BDF8`
    -   `C7` text-3: `#94A3B8`
    -   `C8` text-4: `#CBD5E1`
-   **States** (element changes vs. the primary frame):
    -   `step_1` → `step_1.png` (`400x360dp`), changed region
        `[18, 28.7, 364, 297.3]`
    -   T2 text color `#38BDF8` → `#34D399` at `[275.3, 28.7, 106, 10]`
    -   T2 text resized `97.33x10` → `106x10` at `[275.3, 28.7, 106, 10]`
    -   S1 surface fill `#2563EB` → `#1E293B` at `[18, 60, 114, 48]`
    -   S2 surface fill `#1E293B` → `#2563EB` at `[143.3, 60, 114, 48]`
    -   T6 text resized `132x12` → `114x12` at `[36.7, 157.3, 114, 12]`
    -   T7 text moved `287.33,172.67` → `280,172.67` at `[280, 172.7, 48.7, 12]`
    -   T8 text resized `23.33x10` → `30.67x10` at `[333.3, 172.7, 30.7, 10]`
    -   S5 surface fill `#334155` → `#059669` at `[18, 274, 364, 52]`
-   **Ambiguities** (decide explicitly):
    -   `A1`: S1 looks like a button or chip (rounded surface with one text
        label)
    -   `A2`: S2 looks like a button or chip (rounded surface with one text
        label)
    -   `A3`: S3 looks like a button or chip (rounded surface with one text
        label)
    -   `A4`: S5 looks like a button or chip (rounded surface with one text
        label)
