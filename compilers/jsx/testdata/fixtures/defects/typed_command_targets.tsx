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

// @expect: AE2104
// @forbid: AE2105 AE1058
// @outcome: ok
// Stage 5.2. A native command's target is a node the compiler knows: a ref,
// media or dialog handle the screen has attached, a literal id, a constant or
// prop bound to one, or an element lookup. A bare name that was none of these
// -- a state value, a handler parameter's member, a ref before its `ref={..}`
// -- used to become a node id spelled like the name (`focus(picked)` aimed a
// `FocusNode` at a node called `picked`; `e.currentTarget.scrollTo(..)`
// scrolled the window), and a function the author wrote by a command's name
// (`select`) was taken for the native command, so it never ran. Each of these
// is the script tier now: `warning[AE2104]` where the call could be nothing
// but a scroll of that target, silently where the name may be a helper's.
const FIELD = 'email';
export default function App() {
  const laterRef = useRef(null);
  const [picked, setPicked] = useState('');
  const select = (id) => {
    while (false) {}
    setPicked(id);
  };
  return (
    <Box id="root">
      <Button id="const" onClick={() => focus(FIELD)}>
        focus(FIELD)
      </Button>
      <Button id="helper" onClick={() => select('a')}>
        the author's select
      </Button>
      <Button id="state" onClick={() => Aether.focus(picked)}>
        focus(state)
      </Button>
      <Button id="member" onClick={(e) => e.currentTarget.scrollTo({top: 0})}>
        the event's target
      </Button>
      <Button id="window" onClick={() => window.scrollTo({top: 0})}>
        the window
      </Button>
      <Button id="scroll" onClick={() => Aether.scrollTo(picked, {top: 0})}>
        scrollTo(state)
      </Button>
      <Button id="forward" onClick={() => laterRef.current.focus()}>
        before the ref
      </Button>
      <Input id="later" ref={laterRef} />
      <Button id="known" onClick={() => laterRef.current.focus()}>
        after the ref
      </Button>
      <Button
        id="scroll_arr"
        onClick={() => Aether.scrollTo([picked] as any, {top: 0})}>
        scrollTo(array)
      </Button>
      <Text id="t">{picked}</Text>
    </Box>
  );
}
