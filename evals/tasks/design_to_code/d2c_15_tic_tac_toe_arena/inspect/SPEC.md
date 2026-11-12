# Tic-Tac-Toe Neon Arena (`d2c_15`)

- **Viewport**: `360x380dp` at `1.5x` density
- **Interactive Steps**:
```text
capture initial.png
tap 180 330
capture step_1.png
tap 285 330
capture holdout.png
```

## Measured Mock Calibration (`360x380dp` @ `1.50x` density, `540x570px`)

- **Frame**: `360x380dp`, scale `1.5x` (high confidence, explicit), dark mode, canvas `#090D16`
- **Layout Tree** (dp; IDs match the annotated overlay):

```text
F0 frame [0, 0, 360, 380] | VStack pad 30.7/20/26/20 gaps 35.3,8,26 align center
  G1 group [20.7, 30.7, 319.3, 14] width fill | HStack gap 112 align end justify space-between
    T1 text [20.7, 30.7, 155.3, 14] TS2 18sp w700 #F8FAFC
    T2 text [287.3, 32.7, 52.7, 10.7] TS3 14sp w700 #38BDF8
  R1 repeat x2 vertical pitch 68 [32, 80, 296, 128]
    G2 group [32, 80, 296, 60] | HStack gap 10 align stretch
      S1 surface [32, 80, 92, 60] fill #0F172A radius 10.3 | single child pad 22.7/38.7/20/38 align-x center align-y end
        I1 icon [70, 102.7, 15.3, 17.3] unmatched (see crops) tint #38BDF8
      S2 surface [134, 80, 92, 60] fill #0F172A radius 10.3
      S3 surface [236, 80, 92, 60] fill #0F172A radius 10.3 | single child pad 22.7/38/20/38.7 align-x center align-y end
        I2 icon [274.7, 102.7, 15.3, 17.3] unmatched (see crops) tint #38BDF8
  G3 group [32, 216, 296, 60] | HStack align stretch
    R2 repeat x3 horizontal pitch 102 [32, 216, 296, 60]
      S4 surface [32, 216, 92, 60] fill #0F172A radius 10.3
  G4 group [20, 302, 320, 52] width fill | HStack gap 10 align stretch
    S5 surface [20, 302, 100, 52] fill #2563EB radius 10.3 | single child pad 21.3/26/18/26 align-x center align-y end
      T3 text [46, 323.3, 48, 12.7] TS4 13sp w700 #FFFFFF align center
    S6 surface [130, 302, 100, 52] fill #1E293B radius 10.3 | single child pad 21.3/24/18/24 align-x center align-y end
      T4 text [153.3, 323.3, 53.3, 12.7] TS1 12.5sp w700 #FFFFFF align center
    S7 surface [240, 302, 100, 52] fill #1E293B radius 10.3 | single child pad 21.3/30/20/30 align-x center align-y center
      T5 text [270, 323.3, 40, 10.7] TS1 12.5sp w700 #FFFFFF align center
```

- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: roboto):
  - `TS1`: `fontSize: 12.5`, `fontWeight: 700` (used by T4, T5)
  - `TS2`: `fontSize: 18`, `fontWeight: 700` (used by T1)
  - `TS3`: `fontSize: 14`, `fontWeight: 700` (used by T2)
  - `TS4`: `fontSize: 13`, `fontWeight: 700` (used by T3)
- **Palette** (role: color):
  - `C1` canvas: `#090D16`
  - `C2` surface-1: `#0F172A`
  - `C3` surface-2: `#1E293B`
  - `C4` accent: `#2563EB`
  - `C5` text-primary: `#38BDF8`
  - `C6` text-secondary: `#F8FAFC`
- **States** (element changes vs. the primary frame):
  - `step_1` → `step_1.png` (`360x380dp`), changed region `[20, 32.7, 320, 321.3]`
    - new icon appeared `#38BDF8` at `[172, 102.7, 15.3, 17.3]`
    - new icon appeared `#38BDF8` at `[172, 170.7, 15.3, 17.3]`
    - S5 surface fill `#2563EB` → `#1E293B` at `[20, 302, 100, 52]`
    - S6 surface fill `#1E293B` → `#2563EB` at `[130, 302, 100, 52]`
- **Ambiguities** (decide explicitly):
  - `A1`: S5 looks like a button or chip (rounded surface with one text label)
  - `A2`: S6 looks like a button or chip (rounded surface with one text label)
  - `A3`: S7 looks like a button or chip (rounded surface with one text label)

