// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// @expect: AE1066
// @forbid: AE1047 AE1049
// @outcome: ok
// Stage 1.7. A static value outside an enum-valued attribute's vocabulary is
// `error[AE1066]` naming the value and the words the attribute takes; the
// field is left unset, never defaulted. Every enum arm of the primitives is
// covered below. A native view has its own vocabulary, so the same value on
// one of those is a prop, passed through and unreported.
export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Button id="b1" variant="primry" onTap={() => setCount(count + 1)}>
        typo variant
      </Button>
      <Button id="b2" size="xxl" onTap={() => setCount(count + 1)}>
        typo size
      </Button>
      <Button id="b3" type="sumbit">
        typo button type
      </Button>
      <Image id="i1" src="/a.png" loading="lazily" />
      <Image id="i2" src="/a.png" fetchpriority="urgent" />
      <Image id="i3" src="/a.png" crossorigin="anon" />
      <Image id="i4" src="/a.png" referrerpolicy="never" />
      <Video id="v1" src="/a.mp4" preload="all" />
      <Link id="l1" href="/x" target="_parent">
        frame target
      </Link>
      <Link id="l2" href="/x" prefetch="sometimes">
        typo prefetch
      </Link>
      <Text id="t1" dir="rtl-ish">
        typo dir
      </Text>
      <Text id="t2" a11yLive="loud">
        typo live
      </Text>
      <Input id="in1" autoCapitalize="everything" />
      <Input id="in2" inputMode="digits" />
      <Input id="in3" enterKeyHint="submit" />
      <Input id="in4" syncTrigger="onKeyUp" />
      <Input id="in5" type="emial" />
      <CameraView id="c1" facing="left" />
      <ol id="ol1" type="roman">
        <li>one</li>
      </ol>
      <NativeView id="nv" variant="hero" size="huge" />
      <Text id="t">{count}</Text>
    </Box>
  );
}
