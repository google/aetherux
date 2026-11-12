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

// @forbid: AE2104 AE2105
// @profile: strict
// @outcome: ok
// Stage 1.6. The arguments the option sites used to read past -- the third
// argument of `fetchResource`, `y` of a bare `scrollTo(x, y)`, `+2`,
// `scrollIntoView(false)`, `dispatchAction`'s options in fifth position --
// and the platform spellings of options the wire does carry (React Native's
// `message`, Expo's `allowsEditing`, CSS's `behavior: "auto"`), all lower to
// the command the author asked for, without a word: `strict` compiles this.
export default function App() {
  const [count, setCount] = useState(0);
  const boxRef = useRef(null);
  return (
    <Box id="root">
      <Box id="target" ref={boxRef} />
      <Button
        id="force"
        onTap={() => Aether.fetchResource('r', '/api/r', true)}>
        fetchResource(id, url, force)
      </Button>
      <Button
        id="dispatch"
        onTap={() =>
          Aether.dispatchAction('/api', {a: 1}, undefined, undefined, {
            targetStateKey: 'r',
          })
        }>
        dispatchAction options
      </Button>
      <Button id="message" onTap={() => Aether.share({message: 'hi'})}>
        share message
      </Button>
      <Button
        id="expo"
        onTap={() => Aether.camera.pickImage({allowsEditing: true})}>
        allowsEditing
      </Button>
      <Button id="plus" onTap={() => history.go(+2)}>
        history.go(+2)
      </Button>
      <Button id="end" onTap={() => boxRef.current.scrollIntoView(false)}>
        scrollIntoView(false)
      </Button>
      <Button id="xy" onTap={() => scrollTo(10, 20)}>
        scrollTo(x, y)
      </Button>
      <Button
        id="auto"
        onTap={() => scrollTo('target', {top: 5, behavior: 'auto'})}>
        behavior auto
      </Button>
      <Button
        id="no-prevent"
        onTap={() => boxRef.current.focus({preventScroll: false})}>
        preventScroll false
      </Button>
      <Button id="empty-batch" onTap={() => Aether.batch(() => {})}>
        empty batch
      </Button>
      <Button
        id="hooks"
        onTap={() =>
          Aether.serverAction(
            '/api',
            {a: 1},
            {
              targetStateKey: 'r',
              onSuccess: () => setCount(1),
              onError: () => {},
            },
          )
        }>
        hooks
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
