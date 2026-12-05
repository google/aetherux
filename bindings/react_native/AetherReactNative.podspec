# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

require "json"

package = JSON.parse(File.read(File.join(__dir__, "package.json")))
vendor = File.join(__dir__, "ios", "vendor")

# The Aether iOS SDK and core library, staged by `npm run stage-native-sdk`
# (scripts/stage_native_sdk.py) and shipped in the npm package. The SDK is
# compiled into this pod's module, so the bridge and the SDK share one module.
unless File.exist?(File.join(vendor, "AetherCore.xcframework"))
  raise "[AetherReactNative] ios/vendor is missing. In a checkout of the " \
        "Aether repository, run `npm run stage-native-sdk -- --platform ios` in " \
        "bindings/react_native first."
end

Pod::Spec.new do |s|
  s.name         = "AetherReactNative"
  s.version      = package["version"]
  s.summary      = package["description"]
  s.homepage     = package["homepage"]
  s.license      = package["license"]
  s.authors      = "The Aether Authors"
  s.platforms    = { :ios => "16.0" }
  s.source       = { :git => "https://github.com/google/aetherux.git", :tag => "react-native-v#{s.version}" }
  s.swift_version = "5.9"

  s.source_files = [
    "ios/AetherHostBridge.swift",
    "ios/AetherHostComponentView.{h,mm}",
    "ios/vendor/Sources/**/*.{swift,h}",
  ]
  # The core's C interface is the only public header: the SDK's Swift reads it
  # through the pod's own module. The component view's header pulls in React's
  # C++ headers, which Swift can't import.
  s.public_header_files = "ios/vendor/Sources/**/*.h"
  s.private_header_files = "ios/AetherHostComponentView.h"
  s.vendored_frameworks = "ios/vendor/AetherCore.xcframework"
  s.pod_target_xcconfig = {
    "DEFINES_MODULE" => "YES",
    "SWIFT_OPTIMIZATION_LEVEL[config=Release]" => "-Osize",
  }

  install_modules_dependencies(s)
end
