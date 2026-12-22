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

window.__ae_expr_err = window.__ae_expr_err || function(id, e) {
  if (window.Aether && window.Aether._exprErr) window.Aether._exprErr(id, e);
  else console.error("[Aether Expressions] " + ((e && e.name) ? e.name : "Error") + " in " + id + ": " + ((e && e.message) ? e.message : e));
};
window.__ae_expr_manifest = Object.assign(window.__ae_expr_manifest || {}, {
  "Arithmetic Subtraction": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.counter - 3;
    } catch(err) {
      __ae_expr_err("Arithmetic Subtraction", err);
      return '';
    }
  },
  "Arithmetic Sum": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.counter + 5;
    } catch(err) {
      __ae_expr_err("Arithmetic Sum", err);
      return '';
    }
  },
  "Comparison (Equal True)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.counter == 10;
    } catch(err) {
      __ae_expr_err("Comparison (Equal True)", err);
      return '';
    }
  },
  "Comparison (Not Equal)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.role != 'admin';
    } catch(err) {
      __ae_expr_err("Comparison (Not Equal)", err);
      return '';
    }
  },
  "Logical Conjunction (False)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.is_logged_in && state.has_notifications;
    } catch(err) {
      __ae_expr_err("Logical Conjunction (False)", err);
      return '';
    }
  },
  "Logical Conjunction (True)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.is_logged_in && state.has_notifications;
    } catch(err) {
      __ae_expr_err("Logical Conjunction (True)", err);
      return '';
    }
  },
  "Logical Disjunction (True)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.is_admin || state.is_moderator;
    } catch(err) {
      __ae_expr_err("Logical Disjunction (True)", err);
      return '';
    }
  },
  "Operator Precedence (Sum & Mul)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return 2 + 3 * 4;
    } catch(err) {
      __ae_expr_err("Operator Precedence (Sum & Mul)", err);
      return '';
    }
  },
  "Simple Literal Boolean": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return true;
    } catch(err) {
      __ae_expr_err("Simple Literal Boolean", err);
      return '';
    }
  },
  "Simple Literal Number": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return 123.45;
    } catch(err) {
      __ae_expr_err("Simple Literal Number", err);
      return '';
    }
  },
  "Simple Literal String": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return 'Hello Aether';
    } catch(err) {
      __ae_expr_err("Simple Literal String", err);
      return '';
    }
  },
  "Simple Variable Lookup": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.counter;
    } catch(err) {
      __ae_expr_err("Simple Variable Lookup", err);
      return '';
    }
  },
  "String Concatenation (Str + Var)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return 'ETA: ' + state.eta;
    } catch(err) {
      __ae_expr_err("String Concatenation (Str + Var)", err);
      return '';
    }
  },
  "String Concatenation (Var + Str)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return state.username + ' is online';
    } catch(err) {
      __ae_expr_err("String Concatenation (Var + Str)", err);
      return '';
    }
  },
  "Unary Negation (True to False)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return !state.visible;
    } catch(err) {
      __ae_expr_err("Unary Negation (True to False)", err);
      return '';
    }
  },
  "encodeURIComponent Function": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return encodeURIComponent(state.target);
    } catch(err) {
      __ae_expr_err("encodeURIComponent Function", err);
      return '';
    }
  },
  "formatMessage (Arabic Plural Few 5)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Arabic Plural Few 5)", err);
      return '';
    }
  },
  "formatMessage (Arabic Plural Many 15)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Arabic Plural Many 15)", err);
      return '';
    }
  },
  "formatMessage (Arabic Plural One 1)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Arabic Plural One 1)", err);
      return '';
    }
  },
  "formatMessage (Arabic Plural Other 100)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Arabic Plural Other 100)", err);
      return '';
    }
  },
  "formatMessage (Arabic Plural Two 2)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Arabic Plural Two 2)", err);
      return '';
    }
  },
  "formatMessage (Arabic Plural Zero 0)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Arabic Plural Zero 0)", err);
      return '';
    }
  },
  "formatMessage (Bidi FSI PDI Isolation)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('greeting', { name: state.name });
    } catch(err) {
      __ae_expr_err("formatMessage (Bidi FSI PDI Isolation)", err);
      return '';
    }
  },
  "formatMessage (English Exact =0 Match Overriding Other)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('cart.items', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (English Exact =0 Match Overriding Other)", err);
      return '';
    }
  },
  "formatMessage (Nested Plural Inside Select)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('invite', { gender: state.gender, count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Nested Plural Inside Select)", err);
      return '';
    }
  },
  "formatMessage (Polish Plural Few 2)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('files', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Polish Plural Few 2)", err);
      return '';
    }
  },
  "formatMessage (Polish Plural Many 5)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('files', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Polish Plural Many 5)", err);
      return '';
    }
  },
  "formatMessage (Polish Plural One 1)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('files', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Polish Plural One 1)", err);
      return '';
    }
  },
  "formatMessage (Polish Plural Other 1.5)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('files', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Polish Plural Other 1.5)", err);
      return '';
    }
  },
  "formatMessage (Pound # Locale Number Formatting)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('photos', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Pound # Locale Number Formatting)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural Few 2)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural Few 2)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural Few 22)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural Few 22)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural Many 100)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural Many 100)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural Many 11)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural Many 11)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural Many 5)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural Many 5)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural One 1)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural One 1)", err);
      return '';
    }
  },
  "formatMessage (Russian Plural One 21)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('days', { count: state.count });
    } catch(err) {
      __ae_expr_err("formatMessage (Russian Plural One 21)", err);
      return '';
    }
  },
  "formatMessage (Select Gender)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatMessage('liked', { gender: state.gender });
    } catch(err) {
      __ae_expr_err("formatMessage (Select Gender)", err);
      return '';
    }
  },
  "formatNumber (Compact Millions)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'compact');
    } catch(err) {
      __ae_expr_err("formatNumber (Compact Millions)", err);
      return '';
    }
  },
  "formatNumber (Compact Thousands)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'compact');
    } catch(err) {
      __ae_expr_err("formatNumber (Compact Thousands)", err);
      return '';
    }
  },
  "formatNumber (Currency JPY Zero Decimals)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'currency:JPY');
    } catch(err) {
      __ae_expr_err("formatNumber (Currency JPY Zero Decimals)", err);
      return '';
    }
  },
  "formatNumber (Currency KWD Three Decimals)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'currency:KWD');
    } catch(err) {
      __ae_expr_err("formatNumber (Currency KWD Three Decimals)", err);
      return '';
    }
  },
  "formatNumber (Currency USD Preset)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'currency:USD');
    } catch(err) {
      __ae_expr_err("formatNumber (Currency USD Preset)", err);
      return '';
    }
  },
  "formatNumber (Decimal Preset)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'decimal');
    } catch(err) {
      __ae_expr_err("formatNumber (Decimal Preset)", err);
      return '';
    }
  },
  "formatNumber (Integer Preset)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'integer');
    } catch(err) {
      __ae_expr_err("formatNumber (Integer Preset)", err);
      return '';
    }
  },
  "formatNumber (JSON Options Explicit Locale and Fraction Digits)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, '{"locale":"en-US","style":"decimal","minimumFractionDigits":2,"maximumFractionDigits":2}');
    } catch(err) {
      __ae_expr_err("formatNumber (JSON Options Explicit Locale and Fraction Digits)", err);
      return '';
    }
  },
  "formatNumber (JSON Options Sign Display Always)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, '{"locale":"en-US","style":"percent","maximumFractionDigits":1,"signDisplay":"always"}');
    } catch(err) {
      __ae_expr_err("formatNumber (JSON Options Sign Display Always)", err);
      return '';
    }
  },
  "formatNumber (Negative Currency USD)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'currency:USD');
    } catch(err) {
      __ae_expr_err("formatNumber (Negative Currency USD)", err);
      return '';
    }
  },
  "formatNumber (Percent Preset)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return formatNumber(state.val, 'percent');
    } catch(err) {
      __ae_expr_err("formatNumber (Percent Preset)", err);
      return '';
    }
  },
  "toFixed (ECMA-262 Binary Float Tie 1.005)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return toFixed(state.val, 2);
    } catch(err) {
      __ae_expr_err("toFixed (ECMA-262 Binary Float Tie 1.005)", err);
      return '';
    }
  },
  "toFixed (Padding Zeroes)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return toFixed(state.val, 3);
    } catch(err) {
      __ae_expr_err("toFixed (Padding Zeroes)", err);
      return '';
    }
  },
  "toFixed (Two Digits Rounding)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return toFixed(state.val, 2);
    } catch(err) {
      __ae_expr_err("toFixed (Two Digits Rounding)", err);
      return '';
    }
  },
  "toFixed (Zero Digits Default)": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return toFixed(state.val);
    } catch(err) {
      __ae_expr_err("toFixed (Zero Digits Default)", err);
      return '';
    }
  }
});