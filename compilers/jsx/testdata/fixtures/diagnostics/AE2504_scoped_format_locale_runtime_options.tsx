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

// @expect: AE2504
// @outcome: ok
import {Box, Text, formatNumber} from 'aether-ux';
import {useState} from 'react';

export default function Screen() {
  const [opts] = useState({style: 'currency', currency: 'EUR'});
  return (
    <Box lang="de-DE">
      <Text>{formatNumber(1234.56, opts)}</Text>
    </Box>
  );
}
