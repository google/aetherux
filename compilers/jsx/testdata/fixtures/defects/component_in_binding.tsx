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

// @outcome: ok
// @expect: AE1058
// @forbid: AE2102 AE2106
// A component has no value in an expression binding: a value binding that
// calls one (`"$" + Price(...)` or an attribute `title={Price(...)}`) or that
// references one (`{Price}`) is refused with the tag to write instead. Direct
// JSX child calls (`{Price({cents})}`) and `<Price cents={cents} />` inline.
function Price({cents}) {
  return <Text id="price">{cents / 100}</Text>;
}

export default function App() {
  const [cents] = useState(1999);
  return (
    <Box id="root">
      <Price cents={cents} />
      <Text id="t1">{'$' + Price({cents})}</Text>
      <Box id="b1">{Price({cents})}</Box>
      <Box id="b2" title={Price({cents})} />
      <Text id="t2">{Price}</Text>
    </Box>
  );
}
