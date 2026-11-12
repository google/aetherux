# Podcast Episode Lockup Card (`d2c_02`)

- **Viewport**: `400x200dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
```

## Measured Mock Calibration (`400x200dp` @ `1.50x` density, `600x300px`)

- **Frame**: `400x200dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#18181B`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 200] | VStack pad 22/18/22/18 gap 18 align start justify center
  G1 group [18, 22, 358, 88] | HStack gap 14 align mixed
    S1 surface [18, 22, 88, 88] fill #6366F1 radius 14.8 | VStack pad 29.3/16/24/16 gap 10.7 align center
      T1 text [34.7, 51.3, 55.3, 16] TS3 22.5sp w700 #FFFFFF align center
      T2 text [38, 78, 47.3, 8] TS6 11.5sp w500? #E0E7FF align center
    G2 group [120, 34, 256, 67.3] | VStack gaps 15.3,12.7 align start
      T3 text [120, 34, 152, 9.3] TS2 12sp w700 #A5B4FC
      T4 text [120.7, 58.7, 233.3, 17.3] TS4 19sp w700 #FAFAFA
      T5 text [120.7, 88.7, 255.3, 12.7] TS5 12.5sp w500? #A1A1AA
  S2 surface [18, 128, 364, 50] fill #27272A radius 12.5 width fill | HStack pad 9.3/14/8/14 gaps 8.7,4.7,91.3 align center spacer-before [3]
    S3 surface [32, 147.3, 12, 12] fill #22C55E radius 6 (full)
    T6 text [52.7, 148, 50, 12.7] TS1 13sp w700 #F4F4F5
    T7 text [107.3, 148.7, 77.3, 10.7] TS1 13sp w700 #F4F4F5
    S4 surface [276, 137.3, 92, 32] fill #4F46E5 radius 8.7 | single child pad 12/16/10/16 align-x center align-y end
      T8 text [292, 150, 60.7, 9.3] TS2 12sp w700 #FFFFFF align center
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 13`, `fontWeight: 700` (used by T6, T7)
  - `TS2`: `fontSize: 12`, `fontWeight: 700` (used by T3, T8)
  - `TS3`: `fontSize: 22.5`, `fontWeight: 700` (used by T1)
  - `TS4`: `fontSize: 19`, `fontWeight: 700` (used by T4)
  - `TS5`: `fontSize: 12.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T5)
  - `TS6`: `fontSize: 11.5`, `fontWeight: 500` (weight uncertain: confirm against the spec) (used by T2)
- **Palette** (role: color):
  - `C1` canvas: `#18181B`
  - `C2` surface-1: `#27272A`
  - `C3` accent: `#6366F1`
  - `C4` accent: `#4F46E5`
  - `C5` text-primary: `#FFFFFF`
  - `C6` text-secondary: `#A1A1AA`
  - `C7` text-3: `#F4F4F5`
  - `C8` accent: `#A5B4FC`
  - `C9` accent: `#22C55E`
  - `C10` text-5: `#E0E7FF`
- **Ambiguities** (decide explicitly):
  - `A1`: S4 looks like a button or chip (rounded surface with one text label)

