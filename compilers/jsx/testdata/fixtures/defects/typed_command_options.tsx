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

// @expect: AE2104 AE2105
// @outcome: ok
// Stage 1.6. Every option and argument of a native command is read, and what
// the wire cannot carry is said out loud: `warning[AE2104]` for a value only
// the runtime can compute, a real option the wire has no field for, a spread,
// a missing argument or a body the typed pipeline could not take in full;
// `error[AE2105]` for a name or a word the command does not know. Each of
// these used to be dropped, and the command emitted without it.
export default function App() {
  const [count, setCount] = useState(0);
  const [endpoint, setEndpoint] = useState('/api/a');
  const boxRef = useRef(null);
  return (
    <Box id="root">
      <Box id="target" ref={boxRef} />
      <Button
        id="b1"
        onTap={() =>
          Aether.serverAction(
            '/api/y',
            {},
            {targetStateKey: count > 0 ? 'a' : 'b'},
          )
        }>
        dynamic targetStateKey
      </Button>
      <Button id="b2" onTap={() => Aether.fetchResource('r', {url: [endpoint] as any})}>
        dynamic url
      </Button>
      <Button id="b3" onTap={() => Aether.fetchResource(endpoint)}>
        dynamic id
      </Button>
      <Button
        id="typo"
        onTap={() => Aether.serverAction('/api', {}, {targetStateKy: 'x'})}>
        unknown option
      </Button>
      <Button
        id="uncarried"
        onTap={() =>
          Aether.serverAction('/api', {}, {invalidateTags: ['posts']})
        }>
        real option, no wire form
      </Button>
      <Button
        id="spread"
        onTap={() => Aether.serverAction('/api', {}, {...window.opts})}>
        spread
      </Button>
      <Button id="no-url" onTap={() => Aether.serverAction()}>
        missing URL
      </Button>
      <Button
        id="reducer"
        onTap={() => Aether.dispatchAction('/api', {}, (s) => s)}>
        reducer callback
      </Button>
      <Button
        id="hook"
        onTap={() =>
          Aether.serverAction(
            '/api',
            {},
            {
              onSuccess: () => {
                while (false) {}
                const k = 1;
                setCount(k);
              },
            },
          )
        }>
        hook the pipeline cannot take
      </Button>
      <Button
        id="spec"
        onTap={() => Aether.fetchResource('r', {staleTimeMs: 5000})}>
        resource spec field
      </Button>
      <Button id="no-tag" onTap={() => Aether.invalidateResources()}>
        missing tag pattern
      </Button>
      <Button id="no-delay" onTap={() => Aether.delayed(() => setCount(1))}>
        missing delay
      </Button>
      <Button
        id="extra"
        onTap={() => setTimeout(() => setCount(1), 10, 'extra')}>
        extra timeout arguments
      </Button>
      <Button id="delta" onTap={() => history.go(count)}>
        computed history delta
      </Button>
      <Button
        id="buttons"
        onTap={() =>
          Aether.dialog.show('Unsaved', 'Discard?', [
            {text: 'Save'},
            {text: 'Discard'},
            {text: 'Later'},
          ])
        }>
        button list
      </Button>
      <Button id="files" onTap={() => Aether.share({title: 'T', files: endpoint as any})}>
        share files
      </Button>
      <Button
        id="media"
        onTap={() => Aether.camera.pickImage({mediaTypes: 'Images'})}>
        expo picker option
      </Button>
      <Button
        id="inline"
        onTap={() => boxRef.current.scrollIntoView({inline: 'center'})}>
        inline alignment
      </Button>
      <Button
        id="block"
        onTap={() => boxRef.current.scrollIntoView({block: 'middle'})}>
        unknown block alignment
      </Button>
      <Button id="smooth" onTap={() => scrollTo('target', {smooth: 'yes'})}>
        unknown animation flag
      </Button>
      <Button
        id="prevent"
        onTap={() => boxRef.current.focus({preventScroll: true})}>
        preventScroll
      </Button>
      <Button id="next" onTap={() => Aether.navigate('/x', {scroll: false})}>
        next.js scroll option
      </Button>
      <Button
        id="prefetch"
        onTap={() => Aether.navigate('/x', {prefetch: 'sometimes'})}>
        unknown prefetch strategy
      </Button>
      <Button
        id="batch"
        onTap={() =>
          Aether.batch(() => {
            while (false) {}
            const k = 1;
            setCount(k);
          })
        }>
        batch the pipeline cannot take
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
