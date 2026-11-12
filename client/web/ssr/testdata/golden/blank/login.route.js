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
"a_EmxcVE":(s,p,Aether,v)=>{var event = v;return window.Aether?.auth?._dispatch?.({ op: "sign_out", accountId: "", loginHint: "", onSuccess: () => { ; }, onError: (__err) => ((event) => { ; })({ ...(typeof event === 'object' && event ? event : {}), error: __err }) })},
"a_HDouBI":(s,p,Aether,v)=>{var event = v;window.Aether?.auth?._dispatch?.({ op: "sign_in", accountId: "", loginHint: "", onSuccess: () => { if(window.Aether?.state) { Aether.state["message"] = ""; }; }, onError: (__err) => ((event) => { if(window.Aether?.state) { Aether.state["message"] = ((((s?.['$event.error'] ?? p?.['$event.error'] ?? p?.$event?.error ?? null)) === ("cancelled")) ? ("Sign-in was cancelled.") : ("Sign-in failed. Please try again.")); }; })({ ...(typeof event === 'object' && event ? event : {}), error: __err }) })},
"e_Jk4dGP":(s,p,Aether)=>{var sys = Aether && Aether.sys;return ((s?.["sys.auth.status"] ?? sys?.auth?.status ?? null)) === ("unknown")},
"e_Xn8RjH":(s,p)=>(((s?.message ?? p?.message ?? null)) !== ("")),
"e_aktvMz":(s,p,Aether)=>{var sys = Aether && Aether.sys;return ((s?.["sys.auth.status"] ?? sys?.auth?.status ?? null)) === ("signed_in")},
"e_bfeJDG":(s,p)=>(("Sign in to ") + ({APP_NAME: (s?.APP_NAME ?? p?.APP_NAME ?? null)})),
"e_ol0c4Q":(s,p,Aether)=>{var sys = Aether && Aether.sys;return ((s?.["sys.auth.status"] ?? sys?.auth?.status ?? null)) === ("signed_out")}
});
