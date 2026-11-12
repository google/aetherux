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

// @expect: AE1046
// A `colspan` that is not a positive integer.
export default function App() {
  return (
    <table id="t">
      <tbody id="body">
        <tr id="r1">
          <td id="c1" colspan="0">
            Ada
          </td>
          <td id="c2">Lovelace</td>
        </tr>
      </tbody>
    </table>
  );
}
