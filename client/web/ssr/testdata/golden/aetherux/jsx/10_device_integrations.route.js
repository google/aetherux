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
"a_787kmj":(s,p,Aether)=>{var sys = Aether && Aether.sys;((window.Aether?.isCurrentRouteTrusted?.() || ((navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) && 19 <= 10000)) && navigator.clipboard?.writeText?.("Expo Clipboard Text")); ((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "selection")), (window.Aether?.haptics ? Aether.haptics("selection", { intensity: 0 }) : navigator.vibrate?.(10))); if(window.Aether?.state) { Aether.state["clipboardStatus"] = "✅ Copied \"Expo Clipboard Text\" to clipboard!"; }; setTimeout(() => { if(window.Aether?.state) { Aether.state["clipboardStatus"] = ""; }; }, 2000)},
"a_9M8oCq":(s,p,Aether)=>{var sys = Aether && Aether.sys;((window.Aether?.isCurrentRouteTrusted?.() || ((navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true) && 24 <= 10000)) && navigator.clipboard?.writeText?.("Aether Web Standard Code")); ((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "success")), (window.Aether?.haptics ? Aether.haptics("success", { intensity: 0 }) : navigator.vibrate?.([10, 30, 20]))); if(window.Aether?.state) { Aether.state["clipboardStatus"] = "✅ Copied \"Aether Web Standard Code\" to clipboard!"; }; setTimeout(() => { if(window.Aether?.state) { Aether.state["clipboardStatus"] = ""; }; }, 2000)},
"a_GXZKAL":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["showLiveCamera"] = !Aether.state["showLiveCamera"]; }},
"a_I2FRWT":(s,p,Aether)=>{var sys = Aether && Aether.sys;((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "heavy")), (window.Aether?.haptics ? Aether.haptics("heavy", { intensity: 0 }) : navigator.vibrate?.(50)))},
"a_KGqZJd":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["showInpageModal"] = false; }},
"a_Vu35qQ":(s,p,Aether)=>{var sys = Aether && Aether.sys;((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "success")), (window.Aether?.haptics ? Aether.haptics("success", { intensity: 0 }) : navigator.vibrate?.([10, 30, 20])))},
"a_XLfxSf":(s,p,Aether)=>{return ((window.Aether?.isCurrentRouteTrusted?.() || (navigator.userActivation ? Boolean(navigator.userActivation.isActive) : true)) && navigator.share?.({ title: "Aether UX Web", text: "", url: "https://aetherux.dev", dialogTitle: "" }))
},
"a_XThEba":(s,p,Aether)=>{var sys = Aether && Aether.sys;((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "error")), (window.Aether?.haptics ? Aether.haptics("error", { intensity: 0 }) : navigator.vibrate?.([50, 100, 50, 100])))},
"a_h8oEzb":(s,p,Aether)=>{var sys = Aether && Aether.sys;{(() => { const __present = window.Aether?.dialog?.present; if (typeof __present !== 'function') { console.warn('[Aether] dialog: the runtime has no Aether.dialog.present'); return Promise.resolve(null); } return __present({"type":"confirm","title":"Unsaved Changes","message":"Do you want to save your progress?","confirmLabel":"Confirm","cancelLabel":"Cancel"}).then(__ok => { if (__ok === null) return __ok; if (__ok) { if(window.Aether?.state) { Aether.state["dialogResult"] = "✅ Dialog changes confirmed!"; }; ((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "success")), (window.Aether?.haptics ? Aether.haptics("success", { intensity: 0 }) : navigator.vibrate?.([10, 30, 20]))); } else {  } return __ok; }); })()}},
"a_ipoMpW":(s,p,Aether)=>{{(() => { const __present = window.Aether?.dialog?.present; if (typeof __present !== 'function') { console.warn('[Aether] dialog: the runtime has no Aether.dialog.present'); return Promise.resolve(null); } return __present({"type":"alert","title":"React Native Alert","message":"Triggered natively across platforms!","confirmLabel":"","cancelLabel":""}).then(__ok => { if (__ok === null) return __ok;  return __ok; }); })()}},
"a_rbO65a":()=>(document.getElementById("target_input_field")?.focus()),
"a_slVyKC":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["showInpageModal"] = true; }},
"a_vRvJak":(s,p,Aether)=>{var sys = Aether && Aether.sys;((window.Aether?.state && (Aether.state["sys.haptic.last_type"] = "custom")), (window.Aether?.haptics ? Aether.haptics("custom", { durationMs: 60, intensity: 0 }) : navigator.vibrate?.(60)))},
"a_xHjY0L":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["cameraFacing"] = ((((s?.cameraFacing ?? p?.cameraFacing ?? null)) === ("back")) ? ("front") : ("back")); }},
"e_6SWdpz":(s,p)=>((s?.showLiveCamera ?? p?.showLiveCamera ?? null)),
"e_FpJZGo":(s,p)=>((s?.targetInputField ?? p?.targetInputField ?? null)),
"e_Iugo8i":(s,p)=>(((s?.cameraBarcode ?? p?.cameraBarcode ?? null)) ? (("Scanned: ") + ((s?.cameraBarcode ?? p?.cameraBarcode ?? null))) : ((("Live Viewfinder (") + ((s?.cameraFacing ?? p?.cameraFacing ?? null))) + (" camera)"))),
"e_aPWeVE":(s,p)=>((((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)((s?.clipboardStatus ?? p?.clipboardStatus ?? null))) > (0)),
"e_aswYet":(s,p)=>((s?.showInpageModal ?? p?.showInpageModal ?? null)),
"e_kWZaiJ":(s,p)=>((("Switch to ") + ((((s?.cameraFacing ?? p?.cameraFacing ?? null)) === ("back")) ? ("Front") : ("Back"))) + (" Camera")),
"e_nIAAQU":(s,p)=>((s?.cameraFacing ?? p?.cameraFacing ?? null)),
"e_wOGt3h":(s,p)=>(((s?.showLiveCamera ?? p?.showLiveCamera ?? null)) ? ("Hide camera") : ("Show live camera"))
});
