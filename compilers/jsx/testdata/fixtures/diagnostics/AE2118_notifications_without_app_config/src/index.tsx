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

// @expect: AE2118
// @outcome: ok
// `aether_app_config.json` (next to `src/`) omits `"notifications"`, so
// `useNotifications()` and `Aether.notifications.register()` emit a single AE2118 warning.

/** Diagnostic fixture screen exercising AE2118 when notifications config is absent. */
// tslint:disable-next-line:no-default-export
export default function App() {
  const {permission, requestPermission} = useNotifications();
  return (
    <Box id="root" onNotification={() => {}}>
      <Text>{permission}</Text>
      <Button id="ask" onClick={() => requestPermission()}>
        Enable alerts
      </Button>
      <Button id="reg" onClick={() => Aether.notifications.register()}>
        Register device
      </Button>
    </Box>
  );
}
