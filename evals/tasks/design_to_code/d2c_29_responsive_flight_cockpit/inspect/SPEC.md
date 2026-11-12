# Responsive Flight Telemetry Split-Card (`d2c_29`)

-   **Viewport**: `360x380dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
resize 680 240
capture step_1.png
tap 520 185
capture holdout.png
```

## Measured Mock Calibration (`360x380dp` @ `1.50x` density, `540x570px`)

-   **Frame**: `360x380dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#090D16`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 360, 380] | VStack pad 20 gap 16 align stretch justify center
  S1 surface [20, 20, 320, 154] fill #172554 radius 14.8 width fill | VStack pad 21.3/93.3/20/16 gap 34.7 align start justify center
    T1 text [36.7, 41.3, 144.7, 9.3] TS5 12sp w700 #93C5FD
    G1 group [37.3, 86, 209.3, 22.7] width fill | HStack gap 10 align stretch
      T2 text [37.3, 86, 107.3, 22.7] TS1 30sp w700 #FFFFFF
      T3 text [154.7, 86, 92, 22.7] TS1 30sp w700 #FFFFFF
    G2 group [36.7, 143.3, 152.7, 10.7] | HStack gap 4 align stretch
      T4 text [36.7, 144, 63.3, 10] TS3 13sp w500? #DBEAFE
      T5 text [104.7, 143.3, 84.7, 10.7] TS4 12.5sp w500? #DBEAFE
  S2 surface [20, 190, 320, 170] fill #1E293B radius 14 width fill | VStack pad 22.7/16/16/16 gaps 33.3,24 align start
    G3 group [36, 212.7, 287.3, 14] width fill | HStack gaps 6.7,60.7 align end spacer-before [2]
      T6 text [36, 212.7, 43.3, 13.3] TS2 18sp w700 #38BDF8
      T7 text [86, 212.7, 87.3, 14] TS2 18sp w700 #38BDF8
      T8 text [234, 216, 89.3, 9.3] TS5 12sp w700 #34D399
    G4 group [36.7, 260, 193.3, 12] | HStack gap 4 align start
      T9 text [36.7, 260, 122, 12] TS4 12.5sp w500? #CBD5E1
      T10 text [163.3, 260, 66.7, 9.3] TS3 13sp w500? #CBD5E1
    S3 surface [36, 296, 288, 48] fill #2563EB radius 10.3 width fill | single child pad 20/76/16/77.3 align-x center align-y end
      T11 text [113.3, 315.3, 134.7, 13.3] TS6 14sp w700 #FFFFFF align center
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 30`, `fontWeight: 700` (used by T2, T3)
    -   `TS2`: `fontSize: 18`, `fontWeight: 700` (used by T6, T7)
    -   `TS3`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T4, T10)
    -   `TS4`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T5, T9)
    -   `TS5`: `fontSize: 12`, `fontWeight: 700` (used by T1, T8)
    -   `TS6`: `fontSize: 14`, `fontWeight: 700` (used by T11)
-   **Palette** (role: color):
    -   `C1` canvas: `#090D16`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#172554`
    -   `C4` accent: `#2563EB`
    -   `C5` text-primary: `#FFFFFF`
    -   `C6` text-secondary: `#CBD5E1`
    -   `C7` text-3: `#DBEAFE`
    -   `C8` accent: `#93C5FD`
    -   `C9` accent: `#38BDF8`
    -   `C10` accent: `#34D399`
-   **Responsive Frames**:
    -   `wide` (`680x240dp`): top-level `horizontal`
    -   top-level stack is `vertical` at 360dp but `horizontal` at 680dp
        (breakpoint between them)
    -   S1 width `changed` (320 → 290)
    -   S2 width `changed` (320 → 334)
-   **Ambiguities** (decide explicitly):
    -   `A1`: S3 looks like a button or chip (rounded surface with one text
        label)
