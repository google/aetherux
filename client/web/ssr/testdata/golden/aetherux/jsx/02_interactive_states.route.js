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
"a_DMAOm8":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["count"] = (((s?.count ?? p?.count ?? 0)) - (1)); }},
"a_JoBWcL":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["count"] = (((s?.count ?? p?.count ?? null)) + (1)); }},
"e_9ffRHw":(s,p,Aether)=>((((Aether?.session?.username ?? s?.['session.username'] ?? null)) === ("")) ? ("Stranger") : (((Aether?.session?.username ?? s?.['session.username'] ?? null)) + ("!"))),
"e_RKU5ih":(s,p)=>((s?.zipcode ?? p?.zipcode ?? null)),
"e_U82Dpm":(s,p,Aether)=>{var sys = Aether && Aether.sys;return (((sys?.theme ?? 'light')) === ("dark")) ? ("#0f172a") : ("#f8fafc")},
"e_bsjS4z":(s,p,Aether)=>((Aether?.session?.username ?? s?.['session.username'] ?? null)),
"e_q958mV":(s,p)=>((((s?.zipcode ?? p?.zipcode ?? null)) !== ("")) && (!(new RegExp("^[0-9]{5}$").test((s?.zipcode ?? p?.zipcode ?? null))))),
"e_qPwYwr":(s,p,Aether)=>((Aether?.session?.bio ?? s?.['session.bio'] ?? null)),
"e_tqWKzw":(s,p,Aether)=>(((Aether?.session?.bio ?? s?.['session.bio'] ?? null)) || ("No bio provided"))
});
