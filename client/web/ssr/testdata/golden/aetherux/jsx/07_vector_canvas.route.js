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
"a_8cgHv0":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["bar3"] = ((((s?.bar3 ?? p?.bar3 ?? null)) >= (140)) ? (40) : (((s?.bar3 ?? p?.bar3 ?? null)) + (20))); }},
"a_SImFbb":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["bar2"] = ((((s?.bar2 ?? p?.bar2 ?? null)) >= (140)) ? (40) : (((s?.bar2 ?? p?.bar2 ?? null)) + (20))); }},
"a_nYxxxW":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state["bar1"] = ((((s?.bar1 ?? p?.bar1 ?? null)) >= (140)) ? (40) : (((s?.bar1 ?? p?.bar1 ?? null)) + (20))); }},
"e_4980GZ":(s,p)=>(Number((s?.bar3 ?? p?.bar3 ?? null))),
"e_BDgIbX":(s,p)=>(((("M 60 ") + (("") + ((160) - (Number((s?.bar1 ?? p?.bar1 ?? 0)))))) + (((" C 100 ") + ((160) - (Number((s?.bar1 ?? p?.bar1 ?? 0))))) + ((", 100 ") + ((160) - (Number((s?.bar2 ?? p?.bar2 ?? 0))))))) + ((((", 140 ") + ((160) - (Number((s?.bar2 ?? p?.bar2 ?? 0))))) + ((" C 180 ") + ((160) - (Number((s?.bar2 ?? p?.bar2 ?? 0)))))) + (((", 180 ") + ((160) - (Number((s?.bar3 ?? p?.bar3 ?? 0))))) + ((", 220 ") + ((160) - (Number((s?.bar3 ?? p?.bar3 ?? 0)))))))),
"e_P2H5Zl":(s,p)=>(Number((s?.bar1 ?? p?.bar1 ?? null))),
"e_U82Dpm":(s,p,Aether)=>{var sys = Aether && Aether.sys;return (((sys?.theme ?? 'light')) === ("dark")) ? ("#0f172a") : ("#f8fafc")},
"e_WmYnpc":(s,p)=>((160) - (Number((s?.bar1 ?? p?.bar1 ?? 0)))),
"e_nsATJa":(s,p)=>((160) - (Number((s?.bar3 ?? p?.bar3 ?? 0)))),
"e_qQl6Ov":(s,p)=>((160) - (Number((s?.bar2 ?? p?.bar2 ?? 0)))),
"e_tn7OAU":(s,p,Aether)=>{var sys = Aether && Aether.sys;return (((sys?.theme ?? 'light')) === ("dark")) ? ("#334155") : ("#e2e8f0")},
"e_vK8NwU":(s,p)=>(Number((s?.bar2 ?? p?.bar2 ?? null)))
});
(function(){const g=typeof globalThis!==`undefined`?globalThis:typeof window!==`undefined`?window:this;const __ae_g=g;g.Aether=g.Aether||{};g.Aether.helpers=g.Aether.helpers||{};const Aether=g.Aether;{const __ae_canvas_draw_1=(ctx,frame)=>{const w=frame.width;const h=frame.height;const t=frame.t;ctx.clearRect(0,0,w,h);ctx.strokeStyle=`#10b981`;ctx.lineWidth=2;ctx.beginPath();for(let x=0;x<=w;x+=6){const y=h/2+Math.sin(x*.05+t*3)*32;if(x===0){ctx.moveTo(x,y)}else{ctx.lineTo(x,y)}}ctx.stroke();const p=frame.pointer;const s=frame.scratch;if(!p.isDown){s[1]=0;return}if(s[1]===0){s[0]=p.x;s[1]=1}s[0]+=(p.x-s[0])*Math.min(1,frame.dt*18);const cx=Math.max(0,Math.min(w,s[0]));const cy=h/2+Math.sin(cx*.05+t*3)*32;ctx.strokeStyle=`rgba(148, 163, 184, 0.6)`;ctx.lineWidth=1;ctx.beginPath();ctx.moveTo(cx,0);ctx.lineTo(cx,h);ctx.stroke();ctx.fillStyle=`#10b981`;ctx.beginPath();ctx.arc(cx,cy,5,0,Math.PI*2);ctx.fill();const flip=cx>w-70;ctx.font=`12px sans-serif`;ctx.textAlign=flip?`right`:`left`;ctx.fillText(`y = `+frame.format.toFixed((h/2-cy)/32,2),flip?cx-8:cx+8,16)};try{Object.assign(__ae_g.Aether.helpers,{__ae_canvas_draw_1})}catch(e){}try{__ae_g[`__ae_canvas_draw_1`]=__ae_canvas_draw_1}catch(e){}};})();
