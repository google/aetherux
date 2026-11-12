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

// @expect: AE1099
// @trust: untrusted
// A consequential execute-only tool (no `<form>`) on an untrusted route: there
// is no trusted confirmation surface and no form for the user to submit.
/** Untrusted route fixture verifying AE1099 on execute-only consequential tools. */
// tslint:disable-next-line:no-default-export
export default function Account() {
  useTool('delete_account', {
    description: 'Delete the account permanently',
    consequential: true,
    execute: () => {},
  });
  return <Text>Account settings</Text>;
}
