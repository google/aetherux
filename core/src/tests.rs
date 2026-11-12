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

use super::*;

#[path = "tests/canvas_tests.rs"]
mod canvas_tests;
#[path = "tests/class_binding_tests.rs"]
mod class_binding_tests;
#[path = "tests/command_tests.rs"]
mod command_tests;
#[path = "tests/derived_layout_tests.rs"]
mod derived_layout_tests;
#[path = "tests/parsing_tests.rs"]
mod parsing_tests;
#[path = "tests/reactive_state_tests.rs"]
mod reactive_state_tests;
#[path = "tests/repeater_tests.rs"]
mod repeater_tests;
#[path = "tests/storage_and_scripting_tests.rs"]
mod storage_and_scripting_tests;

use class_binding_tests::*;
use command_tests::*;
use reactive_state_tests::*;
