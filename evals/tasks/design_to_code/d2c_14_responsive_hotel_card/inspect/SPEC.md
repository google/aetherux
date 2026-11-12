# Responsive Hotel Booking Card (`d2c_14`)

- **Viewport**: `360x360dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
resize 640 240
capture step_1.png
tap 520 185
capture holdout.png
```

## Measured Mock Calibration (`360x360dp` @ `1.50x` density, `540x540px`)

- **Frame**: `360x360dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#0F172A`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 360, 360] | VStack pad 20 gap 16 align stretch justify center
  S1 surface [20, 20, 320, 140] fill #1E3A8A radius 14.8 width fill | VStack pad 21.3/65.3/17.3/16 gaps 31.3,26.7 align start
    T1 text [36.7, 41.3, 120.7, 8.7] TS1 12sp w700 #93C5FD
    T2 text [36, 81.3, 238.7, 21.3] TS3 22sp w700 #FFFFFF
    T3 text [36, 129.3, 210.7, 13.3] TS5 13sp w500? #DBEAFE
  S2 surface [20, 176, 320, 164] fill #1E293B radius 14.8 width fill | VStack pad 22.7/16/16/16 gaps 22,19.3 align start
    G1 group [36.7, 198.7, 286.7, 25.3] width fill | HStack gap 94 align center justify space-between
      T4 text [36.7, 198.7, 131.3, 25.3] TS2 24.5sp w700 #34D399
      T5 text [262, 206, 61.3, 9.3] TS1 12sp w700 #FBBF24
    T6 text [36.7, 246, 216, 10.7] TS6 12.5sp w500? #CBD5E1
    S3 surface [36, 276, 288, 48] fill #2563EB radius 10.3 width fill | single child pad 18.7/68/16/68 align-x center align-y end
      T7 text [104.7, 294.7, 150.7, 14] TS4 14sp w700 #FFFFFF align center
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 12`, `fontWeight: 700` (used by T1, T5)
  - `TS2`: `fontSize: 24.5`, `fontWeight: 700` (used by T4)
  - `TS3`: `fontSize: 22`, `fontWeight: 700` (used by T2)
  - `TS4`: `fontSize: 14`, `fontWeight: 700` (used by T7)
  - `TS5`: `fontSize: 13`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T3)
  - `TS6`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T6)
- **Palette** (role: color):
  - `C1` canvas: `#0F172A`
  - `C2` surface-1: `#1E293B`
  - `C3` accent: `#1E3A8A`
  - `C4` accent: `#2563EB`
  - `C5` text-primary: `#FFFFFF`
  - `C6` text-secondary: `#CBD5E1`
  - `C7` text-3: `#DBEAFE`
  - `C8` accent: `#34D399`
  - `C9` accent: `#93C5FD`
  - `C10` accent: `#FBBF24`
- **Responsive Frames**:
  - `wide` (`640x240dp`): top-level `horizontal`
    - top-level stack is `vertical` at 360dp but `horizontal` at 640dp (breakpoint between them)
    - S1 width `changed` (320 → 260)
    - S2 width `changed` (320 → 324)
- **Ambiguities** (decide explicitly):
  - `A1`: S3 looks like a button or chip (rounded surface with one text label)

