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

import DefaultCustomCard, {CustomCard} from '../native_views/CustomCard';

/** Verifies relative `../native_views/*` TypeScript resolution on disk. */
export function LocalNativeViewSmoke(): JSX.Element {
  return (
    <VStack>
      <CustomCard id="named_card" title="Named" description="On-disk path" />
      <DefaultCustomCard id="default_card" title="Default" />
    </VStack>
  );
}
