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
"a_4tQcQb":(s,p,Aether)=>{var navigateTo = function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); };{(typeof navigateTo === 'function' ? navigateTo((s?.prevPath ?? p?.prevPath ?? null), {replace: false, transition: "slide-right", prefetchStrategy: "hover"}) : (window.Aether?.navigate ? Aether.navigate((s?.prevPath ?? p?.prevPath ?? null), {replace: false, transition: "slide-right", prefetchStrategy: "hover"}) : (location.href = (s?.prevPath ?? p?.prevPath ?? null))))}},
"a_IRjR2H":(s,p,Aether)=>{var navigateTo = function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); };{(typeof navigateTo === 'function' ? navigateTo((s?.homePath ?? p?.homePath ?? null), {replace: false, transition: "fade", prefetchStrategy: "hover"}) : (window.Aether?.navigate ? Aether.navigate((s?.homePath ?? p?.homePath ?? null), {replace: false, transition: "fade", prefetchStrategy: "hover"}) : (location.href = (s?.homePath ?? p?.homePath ?? null))))}},
"a_ph3W1L":(s,p,Aether)=>{var navigateTo = function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); };{(typeof navigateTo === 'function' ? navigateTo((s?.nextPath ?? p?.nextPath ?? null), {replace: false, transition: "slide-left", prefetchStrategy: "viewport"}) : (window.Aether?.navigate ? Aether.navigate((s?.nextPath ?? p?.nextPath ?? null), {replace: false, transition: "slide-left", prefetchStrategy: "viewport"}) : (location.href = (s?.nextPath ?? p?.nextPath ?? null))))}},
"e_5U6AQv":(s,p)=>((s?.prevPath ?? p?.prevPath ?? null)),
"e_kIS2Bh":(s,p)=>((s?.nextPath ?? p?.nextPath ?? null))
});
