# Studio Equalizer Preset Rack (`d2c_08`)

- **Viewport**: `400x300dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 200 84
capture step_1.png
tap 320 84
capture holdout.png
```

## Measured Mock Calibration (`400x300dp` @ `1.50x` density, `600x450px`)

- **Frame**: `400x300dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#09090B`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 400, 300] | VStack pad 28/18/24/18 gaps 21.3,14 align stretch
  G1 group [18.7, 28, 362.7, 14.7] width fill | HStack gap 142 align start justify space-between
    T1 text [18.7, 28, 144.7, 14.7] TS4 17sp w700 #FAFAFA
    T2 text [305.3, 29.3, 76, 10.7] TS3 13sp w700 #A855F7
  G2 group [18, 64, 364, 48] width fill | HStack gap 10.7 align stretch
    S1 surface [18, 64, 114, 48] fill #7C3AED radius 10.3 | single child pad 18.7/44/18/46 align-x center align-y center
      T3 text [64, 82.7, 23.3, 11.3] TS2 14sp w700 #FFFFFF align center
    S2 surface [143.3, 64, 114, 48] fill #27272A radius 10.3 | single child pad 20/22/18/22 align-x center align-y center
      T4 text [165.3, 83.3, 70, 10.7] TS3 13sp w700 #FFFFFF align center
    S3 surface [268, 64, 114, 48] fill #27272A radius 10.3 | single child pad 18.7/40/18/40 align-x center align-y center
      T5 text [307.3, 82.7, 34.7, 11.3] TS2 14sp w700 #FFFFFF align center
  S4 surface [18, 126, 364, 150] fill #18181B radius 12.5 width fill | VStack pad 48/32/16/32 gap 10.7 align end
    G3 group [50, 174.7, 300, 64] width fill | HStack gap 52 align stretch
      S5 surface [50, 174.7, 36, 64] fill #38BDF8 radius 6.4
      S6 surface [138, 174.7, 36, 64] fill #10B981 radius 6.4
      S7 surface [226, 174.7, 36, 64] fill #F59E0B radius 6.4
      S8 surface [314, 174.7, 36, 64] fill #EC4899 radius 6.4
    G4 group [53.3, 249.3, 297.3, 10] | HStack gaps 54,49.3,49.3 align stretch
      T6 text [53.3, 250, 30, 9.3] TS1 12sp w700 #E4E4E7
      T7 text [137.3, 250, 37.3, 8.7] TS1 12sp w700 #E4E4E7
      T8 text [224, 249.3, 40.7, 9.3] TS1 12sp w700 #E4E4E7
      T9 text [314, 249.3, 36.7, 9.3] TS1 12sp w700 #E4E4E7
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 12`, `fontWeight: 700` (used by T6, T7, T8, T9)
  - `TS2`: `fontSize: 14`, `fontWeight: 700` (used by T3, T5)
  - `TS3`: `fontSize: 13`, `fontWeight: 700` (used by T2, T4)
  - `TS4`: `fontSize: 17`, `fontWeight: 700` (used by T1)
- **Palette** (role: color):
  - `C1` canvas: `#09090B`
  - `C2` surface-1: `#18181B`
  - `C3` surface-2: `#27272A`
  - `C4` accent: `#7C3AED`
  - `C5` accent: `#10B981`
  - `C6` accent: `#38BDF8`
  - `C7` accent: `#EC4899`
  - `C8` accent: `#F59E0B`
  - `C9` text-primary: `#FAFAFA`
  - `C10` text-secondary: `#E4E4E7`
  - `C11` accent: `#A855F7`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`400x300dp`), changed region `[18, 29.3, 358.7, 166.7]`
    - T2 text resized `76x10.67` → `119.33x10` at `[262, 30, 119.3, 10]`
    - S1 surface fill `#7C3AED` → `#27272A` at `[18, 64, 114, 48]`
    - S2 surface fill `#27272A` → `#7C3AED` at `[143.3, 64, 114, 48]`
    - S5 surface resized `36x64` → `36x96` at `[50, 142.7, 36, 96]`
    - S6 surface resized `36x64` → `36x78` at `[138, 160.7, 36, 78]`
    - S8 surface resized `36x64` → `36x60` at `[314, 178.7, 36, 60]`
    - S7 surface resized `36x64` → `36x48` at `[226, 190.7, 36, 48]`
- **Ambiguities** (decide explicitly):
  - `A1`: S1 looks like a button or chip (rounded surface with one text label)
  - `A2`: S2 looks like a button or chip (rounded surface with one text label)
  - `A3`: S3 looks like a button or chip (rounded surface with one text label)

