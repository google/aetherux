/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#ifndef AETHER_OSS_ADAPTERS_HPP_
#define AETHER_OSS_ADAPTERS_HPP_

#include "aether/aether_config.h"
#include <cstdlib>
#include <cstring>

namespace aether {

inline AetherConfigHooks CreateEnvConfigHooks() {
  AetherConfigHooks hooks{};
  hooks.is_feature_enabled = [](const char* name, AetherRequestHandle*, void*) -> bool {
    const char* val = std::getenv(name);
    return val == nullptr || (std::strcmp(val, "0") != 0 && std::strcmp(val, "false") != 0);
  };
  hooks.get_int_flag = [](const char* name, int64_t def, AetherRequestHandle*, void*) -> int64_t {
    const char* val = std::getenv(name);
    return val ? std::strtoll(val, nullptr, 10) : def;
  };
  hooks.increment_counter = nullptr;
  hooks.record_latency_us = nullptr;
  hooks.user_data = nullptr;
  return hooks;
}

}  // namespace aether

#endif  /* AETHER_OSS_ADAPTERS_HPP_ */
