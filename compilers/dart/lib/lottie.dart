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

/// Signature-accurate subset of `package:lottie/lottie.dart`.
///
/// `Lottie.network(url, repeat: ..., errorBuilder: ...)` lowers to the Aether
/// native Lottie view; `errorBuilder`'s widget is the fallback on clients without it.
library lottie;

import 'widgets.dart';

class Lottie extends Widget {
  const Lottie.network(
    String url, {
    super.key,
    bool? repeat,
    bool? animate,
    bool? reverse,
    double? width,
    double? height,
    BoxFit? fit,
    Widget Function(BuildContext context, Object error, Object? stackTrace)?
    errorBuilder,
  });

  const Lottie.asset(
    String name, {
    super.key,
    bool? repeat,
    bool? animate,
    bool? reverse,
    double? width,
    double? height,
    BoxFit? fit,
    Widget Function(BuildContext context, Object error, Object? stackTrace)?
    errorBuilder,
  });
}
