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

// @expect: AE1045
// A `<th scope>` outside HTML's four scopes (row, col, rowgroup, colgroup).
export default function App() {
  return (
    <table id="t">
      <thead id="head">
        <tr id="r0">
          <th id="h0" scope="column">
            Name
          </th>
        </tr>
      </thead>
      <tbody id="body">
        <tr id="r1">
          <td id="c1">Ada</td>
        </tr>
      </tbody>
    </table>
  );
}
