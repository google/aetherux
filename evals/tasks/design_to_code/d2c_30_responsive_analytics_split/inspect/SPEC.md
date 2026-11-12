# Responsive SaaS Revenue Split-Dashboard (`d2c_30`)

-   **Viewport**: `360x400dp` at `1.5x` density
-   **Interactive Steps**:

```text
capture initial.png
resize 680 260
capture step_1.png
tap 520 198
capture holdout.png
```

## Measured Mock Calibration (`360x400dp` @ `1.50x` density, `540x600px`)

-   **Frame**: `360x400dp`, scale `1.5x` (high confidence, explicit), dark mode,
    canvas `#0F172A`
-   **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 360, 400] | VStack pad 20/20/36/20 gaps 37.3,36,31.3 align mixed
  S1 surface [20, 20, 320, 164] fill #1E293B radius 14.8 width fill | VStack pad 21.3/128/20/16 gap 37.3 align start justify center
    T1 text [36.7, 41.3, 138, 9.3] TS7 12sp w700 #A78BFA
    T2 text [37.3, 88, 174, 28] TS3 30sp w700 #F8FAFC
    G1 group [36.7, 153.3, 157.3, 10.7] | HStack gap 4 align stretch
      T3 text [36.7, 153.3, 122, 10.7] TS6 13.5sp w700 #34D399
      T4 text [163.3, 154, 30.7, 10] TS1 13sp w500? #34D399
  G2 group [36.7, 221.3, 286.7, 14.7] | HStack gap 72 align start justify space-between
    T5 text [36.7, 221.3, 120, 14.7] TS4 15sp w700 #E2E8F0
    T6 text [229.3, 222.7, 94, 10] TS1 13sp w500? #38BDF8
  G3 group [36.7, 272, 199.3, 12.7] | HStack gap 5.3 align start
    T7 text [36.7, 272.7, 80, 12] TS2 12.5sp w500? #94A3B8
    T8 text [122, 272.7, 33.3, 9.3] TS1 13sp w500? #94A3B8
    T9 text [160, 272, 44.7, 10] TS2 12.5sp w500? #94A3B8
    T10 text [210, 272.7, 26, 9.3] TS1 13sp w500? #94A3B8
  S2 surface [36, 316, 288, 48] fill #2563EB radius 10.3 | single child pad 18.7/76/18/76 align-x center align-y center
    T11 text [112, 334.7, 136, 11.3] TS5 14sp w700 #FFFFFF align center
```

-   **Type Styles** (font sizes and line heights are measured from glyph
    heights, typically within 1sp: use them as written rather than re-estimating
    sizes from the image; font metrics assumed: roboto):
    -   `TS1`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T4, T6, T8, T10)
    -   `TS2`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm
        against the spec) (used by T7, T9)
    -   `TS3`: `fontSize: 30`, `fontWeight: 700` (used by T2)
    -   `TS4`: `fontSize: 15`, `fontWeight: 700` (used by T5)
    -   `TS5`: `fontSize: 14`, `fontWeight: 700` (used by T11)
    -   `TS6`: `fontSize: 13.5`, `fontWeight: 700` (used by T3)
    -   `TS7`: `fontSize: 12`, `fontWeight: 700` (used by T1)
-   **Palette** (role: color):
    -   `C1` canvas: `#0F172A`
    -   `C2` surface-1: `#1E293B`
    -   `C3` accent: `#2563EB`
    -   `C4` text-primary: `#F8FAFC`
    -   `C5` text-secondary: `#94A3B8`
    -   `C6` accent: `#34D399`
    -   `C7` text-4: `#E2E8F0`
    -   `C8` accent: `#A78BFA`
    -   `C9` accent: `#38BDF8`
-   **Responsive Frames**:
    -   `wide` (`680x260dp`): top-level `horizontal`
    -   top-level stack is `vertical` at 360dp but `horizontal` at 680dp
        (breakpoint between them)
    -   4 top-level elements at 360dp vs 2 at 680dp
    -   S1 width `changed` (320 → 290)
    -   G2 width `changed` (286.7 → 302)
-   **Ambiguities** (decide explicitly):
    -   `A1`: S2 looks like a button or chip (rounded surface with one text
        label)
