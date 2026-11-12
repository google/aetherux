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

// @expect: AE2106
// @profile: parity
// @outcome: aborted
// `t()` and `i18n.t()` in a handler require a static key literal, selector, or
// prefixed template literal so the screen's message catalog slice is known at
// compile time.
import { useState } from 'react';
import { useTranslation } from 'react-i18next';

export default function App() {
  const { t, i18n } = useTranslation();
  const [dynamicKey] = useState('saved');
  const [msg, setMsg] = useState('');
  return (
    <Box id="root">
      <Button
        id="bare"
        onTap={() => {
          setMsg(t(dynamicKey));
        }}>
        bare
      </Button>
      <Button
        id="member"
        onTap={() => {
          setMsg(i18n.t(dynamicKey));
        }}>
        member
      </Button>
      <Text id="m">{msg}</Text>
    </Box>
  );
}
