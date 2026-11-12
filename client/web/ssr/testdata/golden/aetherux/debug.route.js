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
"a_YQNUgT":(s,p,Aether)=>{var sys = Aether && Aether.sys;{(() => { const __t = String(((s?.aiPrompt ?? p?.aiPrompt ?? null)) ?? ''); return (window.Aether?.isCurrentRouteTrusted?.() || ((navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) && __t.length <= 10000)) && navigator.clipboard?.writeText?.(__t); })(); ((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "success")), (window.Aether?.haptics ? Aether.haptics("success", { intensity: 0 }) : navigator.vibrate?.([10, 30, 20]))); if(window.Aether?.state) { Aether.state["aiCopied"] = true; }; setTimeout(() => { if(window.Aether?.state) { Aether.state["aiCopied"] = false; }; }, 2000)}},
"a_fDlknh":(s,p,Aether)=>{var sys = Aether && Aether.sys;{(() => { const __t = String(((s?.reproCommand ?? p?.reproCommand ?? null)) ?? ''); return (window.Aether?.isCurrentRouteTrusted?.() || ((navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) && __t.length <= 10000)) && navigator.clipboard?.writeText?.(__t); })(); ((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "success")), (window.Aether?.haptics ? Aether.haptics("success", { intensity: 0 }) : navigator.vibrate?.([10, 30, 20]))); if(window.Aether?.state) { Aether.state["copied"] = true; }; setTimeout(() => { if(window.Aether?.state) { Aether.state["copied"] = false; }; }, 2000)}},
"e_1k9TUl":(s,p,Aether)=>(((s?.isEmbedded ?? p?.isEmbedded ?? null)) ? ((((("Jump to line ") + ((s?.errorLine ?? p?.errorLine ?? null))) + (", col ")) + ((s?.errorCol ?? p?.errorCol ?? null))) + (" in editor")) : ("Open in Aether Studio")),
"e_6mgHpA":(s,p,Aether)=>(((s?.isEmbedded ?? p?.isEmbedded ?? null)) ? ((((("Error in Editor (line ") + ((s?.errorLine ?? p?.errorLine ?? null))) + (":")) + ((s?.errorCol ?? p?.errorCol ?? null))) + (")")) : ("Aether Studio")),
"e_6qvnhM":(s,p)=>((((("Jump to line ") + ((s?.errorLine ?? p?.errorLine ?? null))) + (", col ")) + ((s?.errorCol ?? p?.errorCol ?? null))) + (" in editor")),
"e_DwNL93":(s,p)=>(((s?.aiCopied ?? p?.aiCopied ?? null)) ? ("#238636") : ("#21262d")),
"e_I0bEm5":(s,p)=>(((s?.copied ?? p?.copied ?? null)) ? ("Copied") : ("Copy")),
"e_K2IjZj":(s,p)=>((((s?.route ?? p?.route ?? null))?.startsWith("/")) ? ((s?.route ?? p?.route ?? null)) : (("/") + ((s?.route ?? p?.route ?? null)))),
"e_K7zNy0":(s,p)=>(((s?.isEmbedded ?? p?.isEmbedded ?? null)) ? ("pointer") : ("default")),
"e_QB0P1m":(s,p)=>(((s?.isEmbedded ?? p?.isEmbedded ?? null)) ? ("underline") : ("none")),
"e_SHXNWP":(s,p)=>(((s?.aiCopied ?? p?.aiCopied ?? null)) ? ("Copied") : ("Copy")),
"e_TGBgVy":(s,p)=>(((s?.isEmbedded ?? p?.isEmbedded ?? null)) ? ("Jump to ") : ("Open in ")),
"e_XniDyT":(s,p)=>(((("line ") + ((s?.errorLine ?? p?.errorLine ?? null))) + (":")) + ((s?.errorCol ?? p?.errorCol ?? null))),
"e_jzDtMz":(s,p)=>(((s?.copied ?? p?.copied ?? null)) ? ("#238636") : ("#21262d")),
"e_lykJdQ":(s,p)=>((s?.hasFix ?? p?.hasFix ?? null)),
"s_YRPbRn":{sandbox:"s_YRPbRn"},
"s_bS5zAq":{sandbox:"s_bS5zAq"},
"s_i3tYM4":{sandbox:"s_i3tYM4"}
});
