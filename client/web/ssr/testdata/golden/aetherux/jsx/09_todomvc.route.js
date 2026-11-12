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
"a_0DkBFP":(s,p,Aether)=>{var item = p?.item;if(window.Aether?.storage) { Aether.storage["todoList"] = (((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => ((t?.id)) !== ((item?.id))) : [])((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null))); }},
"a_HyAzIr":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["filter"] = "completed"; }},
"a_K5GKg3":(s,p,Aether)=>{var item = p?.item;if(window.Aether?.storage) { Aether.storage["todoList"] = (((__ae_r) => Array.isArray(__ae_r) ? __ae_r.map((t) => (((t?.id)) === ((item?.id))) ? ({id: (t?.id), text: (t?.text), completed: !((t?.completed))}) : (t)) : [])((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null))); }},
"a_Nmp8nI":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["_ae_snap_storage_todoList"] = ((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null)); }; if(window.Aether?.storage) { Aether.storage["todoList"] = ((((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.todoInput ?? p?.todoInput ?? null))?.trim())) > (0)) && ((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)((s?._ae_snap_storage_todoList ?? p?._ae_snap_storage_todoList ?? null))) < (24))) ? (([])?.concat((s?._ae_snap_storage_todoList ?? p?._ae_snap_storage_todoList ?? null), [{id: ("todo_") + (Date.now()), text: ((s?.todoInput ?? p?.todoInput ?? null))?.trim(), completed: false}])) : ((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null))); }; if(window.Aether?.state) { Aether.state["todoInput"] = ((((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((s?.todoInput ?? p?.todoInput ?? null))?.trim())) > (0)) && ((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)((s?._ae_snap_storage_todoList ?? p?._ae_snap_storage_todoList ?? null))) < (24))) ? ("") : ((s?.todoInput ?? p?.todoInput ?? null))); }},
"a_Zlqyvn":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["filter"] = "all"; }},
"a_pcf7G0":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["filter"] = "active"; }},
"a_wOuB7m":(s,p,Aether)=>{if(window.Aether?.storage) { Aether.storage["todoList"] = (((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => !((t?.completed))) : [])((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null))); }},
"e_4cc0PB":(s,p)=>{var item = p?.item;return (item?.text)},
"e_5dMJZE":(s,p)=>(((__v)=>(__v==="destructive"||__v==="danger"?"ae-button-danger":__v==="primary"||__v==="secondary"||__v==="outline"||__v==="ghost"?"ae-button-"+__v:""))(String(((((s?.filter ?? p?.filter ?? null)) === ("completed")) ? ("primary") : ("ghost"))??"").trim().toLowerCase())),
"e_FZCa1c":(s,p)=>((((s?.filter ?? p?.filter ?? null)) === ("active")) ? ("primary") : ("ghost")),
"e_RJJng8":(s,p,Aether)=>((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => (t?.completed)) : [])((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null)))) === (0)),
"e_RUwlEA":(s,p)=>{var item = p?.item;return ((item?.completed)) ? ("var(--color-text-muted)") : ("var(--color-text)")},
"e_Whvha3":(s,p)=>{var item = p?.item;return (((s?.filter ?? p?.filter ?? null)) === ("active")) ? (!((item?.completed))) : ((((s?.filter ?? p?.filter ?? null)) === ("completed")) ? ((item?.completed)) : (true))},
"e_diFjRV":(s,p)=>(((__v)=>(__v==="destructive"||__v==="danger"?"ae-button-danger":__v==="primary"||__v==="secondary"||__v==="outline"||__v==="ghost"?"ae-button-"+__v:""))(String(((((s?.filter ?? p?.filter ?? null)) === ("active")) ? ("primary") : ("ghost"))??"").trim().toLowerCase())),
"e_ihMMOC":(s,p,Aether)=>{var item = p?.item;return (((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => !((t?.completed))) : [])((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null)))) + (" ")) + (((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)(((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => !((t?.completed))) : [])((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null)))) === (1)) ? ("item") : ("items"))) + (" left")},
"e_mWZ7eD":(s,p)=>((((s?.filter ?? p?.filter ?? null)) === ("all")) ? ("primary") : ("ghost")),
"e_mYU9bR":(s,p)=>((s?.todoInput ?? p?.todoInput ?? null)),
"e_sJCzlJ":(s,p,Aether)=>((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)((Aether?.storage?.todoList ?? s?.['storage.todoList'] ?? null))) > (0)),
"e_uGHtmN":(s,p)=>{var item = p?.item;return (item?.completed)},
"e_wXV6JD":(s,p)=>((((s?.filter ?? p?.filter ?? null)) === ("completed")) ? ("primary") : ("ghost")),
"e_yPXvAE":(s,p)=>(((__v)=>(__v==="destructive"||__v==="danger"?"ae-button-danger":__v==="primary"||__v==="secondary"||__v==="outline"||__v==="ghost"?"ae-button-"+__v:""))(String(((((s?.filter ?? p?.filter ?? null)) === ("all")) ? ("primary") : ("ghost"))??"").trim().toLowerCase())),
"e_zNPueE":(s,p)=>{var item = p?.item;return ((item?.completed)) ? ("line-through") : ("")}
});
