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

window.__ae_expr_manifest=Object.assign(window.__ae_expr_manifest||{},{
"a_0tP3lA":()=>(window.Aether?.i18n?.changeLanguage?.("ar-XB")),
"a_9uOFH1":()=>(window.Aether?.i18n?.changeLanguage?.("en-XA")),
"a_BFzMx3":(s,p,Aether)=>{var navigateTo = function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); };{(typeof navigateTo === 'function' ? navigateTo(-1) : (window.Aether?.router ? Aether.router.back() : history.back()))}},
"a_bNuGaZ":(s,p,Aether)=>{var sys = Aether && Aether.sys;var navigateTo = function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); };{((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "medium")), (window.Aether?.haptics ? Aether.haptics("medium", { intensity: 0 }) : navigator.vibrate?.(30))); (typeof navigateTo === 'function' ? navigateTo("/dev_menu", {replace: true}) : (window.Aether?.navigate ? Aether.navigate("/dev_menu", {replace: true}) : location.replace("/dev_menu")))}},
"a_kfqih2":()=>(window.Aether?.i18n?.changeLanguage?.("")),
"a_xHmyAe":(s,p,Aether)=>{var sys = Aether && Aether.sys;var navigateTo = function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); };{((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "medium")), (window.Aether?.haptics ? Aether.haptics("medium", { intensity: 0 }) : navigator.vibrate?.(30))); (typeof navigateTo === 'function' ? navigateTo("/index") : (window.Aether?.navigate ? Aether.navigate("/index") : (location.href = "/index")))}}
});
