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
"a_5cqJgN":()=>(window.Aether?.i18n?.changeLanguage?.("ja")),
"a_8HzObZ":()=>(window.Aether?.i18n?.changeLanguage?.("ar")),
"a_C8e0fw":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["count"] = ((((s?.count ?? p?.count ?? null)) < (12)) ? (((s?.count ?? p?.count ?? null)) + (1)) : (12)); }},
"a_G1Zsy4":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["gender"] = "male"; }},
"a_T4b0kQ":()=>(window.Aether?.i18n?.changeLanguage?.("es")),
"a_cP9rTU":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["place"] = ((((s?.place ?? p?.place ?? null)) >= (24)) ? (1) : (((s?.place ?? p?.place ?? null)) + (1))); }},
"a_iqnJXf":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["gender"] = "female"; }},
"a_kfqih2":()=>(window.Aether?.i18n?.changeLanguage?.("")),
"a_lbjZ5T":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["gender"] = "other"; }},
"a_pZ87BB":()=>(window.Aether?.i18n?.changeLanguage?.("en")),
"a_pivbYM":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["count"] = 100; }},
"a_x9e1UL":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["count"] = ((((s?.count ?? p?.count ?? null)) > (0)) ? (((s?.count ?? p?.count ?? 0)) - (1)) : (0)); }},
"e_1Di0pA":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.rtl.logoAlt")),
"e_1OZjG7":(s)=>((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)((s?.displayName ?? null))) > (0)),
"e_4CJFzj":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.format.rich")),
"e_6SOEls":(s,p,Aether)=>(Aether.formatList(["Ada", "Grace", "Linus"])),
"e_7IXdUK":(s,p,Aether)=>(Aether.formatDateTime(1767225600000, "long")),
"e_7XANgq":(s,p,Aether)=>(Aether.formatNumber(0.256, "percent")),
"e_FfmkjV":(s,p,Aether)=>(Aether.formatMessageRuns("i18n_demo.format.rich")),
"e_Fq91Lb":(s,p,Aether)=>(Aether.formatNumber(1234567, "compact")),
"e_GxN7rb":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.format.due", {days: 3})),
"e_HJqn0s":(s,p,Aether)=>{var sys = Aether && Aether.sys;return Aether.formatMessage("i18n_demo.format.body", {tag: (sys?.deviceLocale ?? null)})},
"e_NL1sLs":(s,p,Aether)=>(Aether.formatNumber(1234.5, {preset: "currency:JPY", locale: "ja-JP"})),
"e_NQY2SW":(s,p)=>((s?.displayName ?? p?.displayName ?? null)),
"e_YWzJ6A":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.form.namePlaceholder")),
"e_Yic6V1":(s,p,Aether)=>{var sys = Aether && Aether.sys;return Aether.formatMessage("i18n_demo.language.deviceLocale", {tag: (sys?.deviceLocale ?? null)})},
"e_fKPeNu":(s,p,Aether)=>(Aether.formatNumber(1234.5, "currency:EUR")),
"e_i7NKoM":(s,p,Aether)=>{var sys = Aether && Aether.sys;return Aether.formatMessage("i18n_demo.language.direction", {dir: (sys?.dir ?? null)})},
"e_nP0kBX":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.plural.decrement")),
"e_o4TFcu":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.context.invite", {context: (s?.gender ?? p?.gender ?? null)})),
"e_oLXzpz":(s,p,Aether)=>{var sys = Aether && Aether.sys;return Aether.formatMessage("i18n_demo.language.active", {language: (sys?.locale ?? null)})},
"e_q9WkUY":(s,p,Aether)=>(Aether.formatRelativeTime(-1, "day", {numeric: "auto"})),
"e_rwkdDG":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.format.basket", {items: "[\"tea\",\"milk\",\"bread\"]"})),
"e_uiipXR":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.ordinal.place", {count: (s?.place ?? p?.place ?? null), ordinal: true})),
"e_vmGc4c":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.plural.items", {count: (s?.count ?? p?.count ?? null)})),
"e_wWo5oq":(s,p,Aether)=>(Aether.formatNumber(1234567.891)),
"e_yCM9Zj":(s,p,Aether)=>(Aether.formatMessage("i18n_demo.plural.increment"))
});
