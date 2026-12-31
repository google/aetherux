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

//! Embedded JS runtime bootstrap (`BOOTSTRAP_JS`) and sandbox intrinsics freeze (`FREEZE_JS`).

#![allow(dead_code)]

/// Standard bootstrap evaluated once per realm. The storage functions pass
/// an empty namespace on purpose: the namespace is bound in Rust from the
/// invocation, never taken from the script.
#[cfg(feature = "boa_scripting")]
pub(crate) const BOOTSTRAP_JS: &str = r#"
globalThis.console = globalThis.console || {
  _fmt: function(args) {
    return Array.prototype.slice.call(args).map(function(a) {
      if (typeof a === 'object' && a !== null) {
        try { return JSON.stringify(a); } catch (_) { return String(a); }
      }
      return String(a);
    }).join(' ');
  },
  log: function() { __aether_console_log__('log', this._fmt(arguments)); },
  info: function() { __aether_console_log__('info', this._fmt(arguments)); },
  warn: function() { __aether_console_log__('warn', this._fmt(arguments)); },
  error: function() { __aether_console_log__('error', this._fmt(arguments)); },
  debug: function() { __aether_console_log__('debug', this._fmt(arguments)); }
};

globalThis._aether_callbacks = {};
globalThis._aether_plugin_queue = {
  push: function(item) {
    if (item && item.plugin) {
      __aether_enqueue_plugin__(item.plugin, item.method || '', item.callbackId || '', item.params || {});
    }
  }
};
const __aether_active_rloc_ids__ = Object.create(null);
// Returns whether a callback with that id was registered in this realm, so
// the host can find the realm a pending callback belongs to.
globalThis._aether_resolve_callback = function(callbackId, success, result) {
  const cb = globalThis._aether_callbacks[callbackId];
  if (cb) {
    try {
      cb(success, result || {});
    } catch(e) {
      if (globalThis.console && globalThis.console.error) globalThis.console.error(e);
    }
    const cbStr = String(callbackId);
    if (cbStr.indexOf('sse_') !== 0 && cbStr.indexOf('hev_') !== 0 && !__aether_active_rloc_ids__[cbStr]) {
      delete globalThis._aether_callbacks[callbackId];
    }
    return true;
  }
  return false;
};

const __aether_sse__ = Object.freeze((function() {
  const subs = Object.create(null);
  let seq = 0;
  function safeInvoke(fn, arg) {
    if (typeof fn !== 'function') return;
    try {
      fn(arg);
    } catch (e) {
      if (globalThis.console && globalThis.console.error) globalThis.console.error(e);
    }
  }
  function unsubscribeById(id) {
    if (!id || !subs[id]) return false;
    delete subs[id];
    delete globalThis._aether_callbacks[id];
    globalThis._aether_plugin_queue.push({
      plugin: 'sse',
      method: 'unsubscribe',
      callbackId: '',
      params: { subscriptionId: id }
    });
    return true;
  }
  return {
    subscribe: function(channels, options) {
      const hasObjFirst = channels && typeof channels === 'object' && !Array.isArray(channels);
      const opts = hasObjFirst ? channels : ((options && typeof options === 'object') ? options : {});
      const raw = hasObjFirst ? [] : (Array.isArray(channels) ? channels : (channels ? [channels] : []));
      const channelList = [];
      for (let i = 0; i < raw.length; i++) {
        const c = String(raw[i] == null ? '' : raw[i]).trim();
        if (c.length > 0) channelList.push(c);
      }
      const endpoint = typeof opts.endpoint === 'string' ? opts.endpoint.trim() : '';
      if (channelList.length === 0 && !endpoint) {
        return function() {};
      }
      const reconnect = opts.reconnect !== false;
      const isEndpoint = channelList.length === 0;
      const subKey = isEndpoint ? endpoint : channelList.slice().sort().join(',');
      const id = 'sse_' + (++seq) + '_' + Math.random().toString(36).substring(2, 9);
      subs[id] = { key: subKey, isEndpoint: isEndpoint };
      globalThis._aether_callbacks[id] = function(success, result) {
        if (!subs[id]) return;
        if (!success) {
          delete subs[id];
          delete globalThis._aether_callbacks[id];
          const msg = (result && result.error) ? String(result.error) : 'SSE error';
          const err = new Error(msg);
          if (msg.indexOf('SecurityError:') === 0) err.name = 'SecurityError';
          safeInvoke(opts.onError, err);
          return;
        }
        const rawBody = (result && typeof result.body === 'string') ? result.body : '';
        if (!rawBody) return;
        let env = null;
        try { env = JSON.parse(rawBody); } catch (_) { return; }
        if (!env || typeof env !== 'object') return;
        if (env.kind === 'closed') {
          delete subs[id];
          delete globalThis._aether_callbacks[id];
          safeInvoke(opts.onClose);
          return;
        }
        if (env.kind === 'error') {
          const msg = String(env.error || 'SSE error');
          const err = new Error(msg);
          if (msg.indexOf('SecurityError:') === 0) err.name = 'SecurityError';
          safeInvoke(opts.onError, err);
          return;
        }
        if (env.kind === 'connected') {
          let info = { transport: 'sse' };
          if (typeof env.data === 'string' && env.data.length > 0) {
            try { info = JSON.parse(env.data); } catch (_) {}
          }
          safeInvoke(opts.onConnected, info);
          return;
        }
        if (env.kind === 'event') {
          const evName = typeof env.event === 'string' ? env.event : 'message';
          const evData = typeof env.data === 'string' ? env.data : '';
          safeInvoke(opts.onEvent, { event: evName, data: evData });
          let parsed = null;
          if (evData.length > 0) {
            try { parsed = JSON.parse(evData); } catch (_) {}
          }
          if (evName === 'connected') {
            safeInvoke(opts.onConnected, (parsed && typeof parsed === 'object') ? parsed : { transport: 'sse' });
          } else if (parsed && typeof parsed === 'object') {
            if (evName === 'layout_response' || evName === 'layout_update' || evName === 'layout') {
              safeInvoke(opts.onLayoutResponse, parsed);
            }
            const delta = parsed.state_delta || parsed.stateDelta || parsed.patch || parsed.operations || parsed.dynamic_state;
            if (delta !== undefined) {
              safeInvoke(opts.onStateDelta, delta);
            }
          }
        }
      };
      globalThis._aether_plugin_queue.push({
        plugin: 'sse',
        method: 'subscribe',
        callbackId: id,
        params: { subscriptionId: id, channels: channelList, endpoint: endpoint, reconnect: reconnect }
      });
      return function() {
        unsubscribeById(id);
      };
    },
    unsubscribe: function(subscriptionKey) {
      if (!subscriptionKey) return;
      const key = String(subscriptionKey).trim();
      if (unsubscribeById(key)) return;
      const normalized = key.split(',').map(function(s) { return s.trim(); }).filter(Boolean).sort().join(',');
      const ids = Object.keys(subs);
      for (let i = 0; i < ids.length; i++) {
        const id = ids[i];
        if (subs[id] && (subs[id].key === key || (!subs[id].isEndpoint && normalized && subs[id].key === normalized))) {
          unsubscribeById(id);
        }
      }
    },
    unsubscribeAll: function() {
      const ids = Object.keys(subs);
      for (let i = 0; i < ids.length; i++) {
        unsubscribeById(ids[i]);
      }
    }
  };
})());

// `Aether.onHostEvent`. The store holds the events; `hev_*` is the callback the
// host resolves whenever one may be waiting. Each call takes a single event, so
// one slow listener doesn't use up the time of the next event's.
const __aether_host_events__ = Object.freeze((function() {
  const MAX_LISTENERS = 64;
  const MAX_STORES = 32;
  let seq = 0;
  const stores = Object.create(null);
  const order = [];

  function drop(storeId) {
    delete globalThis._aether_callbacks[stores[storeId].id];
    delete stores[storeId];
    order.splice(order.indexOf(storeId), 1);
  }

  // The listeners of the screen that is running; a new route starts empty.
  function current(create) {
    const ctx = __aether_router_loc_context__();
    const sid = ctx.storeId;
    if (stores[sid] && stores[sid].epoch !== ctx.epoch) drop(sid);
    if (!stores[sid] && create) {
      if (order.length >= MAX_STORES) drop(order[0]);
      const id = 'hev_' + (++seq) + '_' + Math.random().toString(36).substring(2, 9);
      stores[sid] = { sid: sid, epoch: ctx.epoch, id: id, listeners: [] };
      order.push(sid);
      globalThis._aether_callbacks[id] = function() { deliver(id); };
    }
    return stores[sid];
  }

  // Asks the host for a call of the callback, now and after every event.
  function subscribe(st) {
    globalThis._aether_plugin_queue.push({ plugin: 'host', method: 'eventsSubscribe', callbackId: st.id, params: {} });
  }

  function deliver(id) {
    const st = current(false);
    if (!st || st.id !== id) return;
    const types = st.listeners.map(function(l) { return l.type; });
    const event = __aether_take_host_event__(types);
    if (!event) return;
    if (event.more) subscribe(st);
    const now = st.listeners.slice();
    for (let i = 0; i < now.length; i++) {
      if (!now[i].active || now[i].type !== event.type) continue;
      try {
        now[i].fn(JSON.parse(event.payload));
      } catch (e) {
        if (globalThis.console && globalThis.console.error) globalThis.console.error(e);
      }
    }
  }

  return {
    on: function(type, fn) {
      const none = function() {};
      if (typeof type !== 'string' || !type || typeof fn !== 'function') return none;
      // `undefined`: this script gets no host events.
      if (__aether_take_host_event__([]) === undefined) return none;
      const st = current(true);
      if (st.listeners.length >= MAX_LISTENERS) return none;
      const entry = { type: type, fn: fn, active: true };
      st.listeners.push(entry);
      subscribe(st);
      return function() {
        if (!entry.active) return;
        entry.active = false;
        st.listeners.splice(st.listeners.indexOf(entry), 1);
        if (st.listeners.length === 0 && stores[st.sid] === st) drop(st.sid);
      };
    }
  };
})());

const __aether_router_loc__ = Object.freeze((function() {
  const MAX_SEARCH = 65536;
  const MAX_HASH = 65536;
  const MAX_STATE = 262144;
  const MAX_TITLE = 4096;
  const MAX_STORES = 32;
  const MAX_LISTENERS = 64;
  let seq = 0;
  const storeStates = Object.create(null);
  const storeOrder = [];

  function decodePart(s) {
    try { return decodeURIComponent(s.replace(/\+/g, ' ')); } catch (_) { return s; }
  }

  function encodePart(s) {
    return encodeURIComponent(s)
      .replace(/[!'()~]/g, function(c) { return '%' + c.charCodeAt(0).toString(16).toUpperCase(); })
      .replace(/%20/g, '+');
  }

  function parseRoute(raw) {
    const str = typeof raw === 'string' ? raw : '';
    const hIdx = str.indexOf('#');
    const hash = hIdx >= 0 && hIdx + 1 < str.length ? str.slice(hIdx) : '';
    const beforeHash = hIdx >= 0 ? str.slice(0, hIdx) : str;
    const qIdx = beforeHash.indexOf('?');
    const search = qIdx >= 0 && qIdx + 1 < beforeHash.length ? beforeHash.slice(qIdx) : '';
    const pathname = qIdx >= 0 ? beforeHash.slice(0, qIdx) : beforeHash;
    return { pathname: pathname, search: search, hash: hash };
  }

  function dropCallback(st, sendUnsub) {
    if (!st.subId) return;
    const old = st.subId;
    st.subId = null;
    delete __aether_active_rloc_ids__[old];
    delete globalThis._aether_callbacks[old];
    if (sendUnsub) {
      globalThis._aether_plugin_queue.push({
        plugin: 'router',
        method: 'locationUnsubscribe',
        callbackId: '',
        params: { subscriptionId: old }
      });
    }
  }

  function flushPending(st) {
    if (st.pendingUnsub.length > 0) {
      const ids = st.pendingUnsub.splice(0, st.pendingUnsub.length);
      for (let i = 0; i < ids.length; i++) {
        globalThis._aether_plugin_queue.push({
          plugin: 'router',
          method: 'locationUnsubscribe',
          callbackId: '',
          params: { subscriptionId: ids[i] }
        });
      }
    }
    if (st.needsSub) {
      st.needsSub = false;
      if (st.listeners.length > 0 || st.hasPushed) ensureSubscribed(st);
    }
  }

  function dropOrDefer(st, canMutate) {
    if (!st.subId) return;
    if (canMutate) {
      dropCallback(st, true);
    } else {
      st.pendingUnsub.push(st.subId);
      dropCallback(st, false);
    }
  }

  function getStoreState(canMutate) {
    const ctx = __aether_router_loc_context__();
    const sid = ctx && typeof ctx.storeId === 'string' ? ctx.storeId : '0';
    const epoch = ctx && typeof ctx.epoch === 'string' ? ctx.epoch : '0:';
    const route = ctx && typeof ctx.route === 'string' ? ctx.route : '';
    const activeRoute = ctx && typeof ctx.activeRoute === 'string' ? ctx.activeRoute : '';
    let st = storeStates[sid];
    if (!st) {
      if (storeOrder.length >= MAX_STORES) {
        const oldest = storeOrder.shift();
        if (oldest !== undefined && storeStates[oldest]) {
          dropCallback(storeStates[oldest], false);
          delete storeStates[oldest];
        }
      }
      const p = parseRoute(route);
      st = {
        sid: sid,
        epoch: epoch,
        seedRoute: route,
        activeRoute: activeRoute,
        subId: null,
        hasPushed: false,
        listeners: [],
        pendingUnsub: [],
        needsSub: false,
        cur: { pathname: p.pathname, search: p.search, hash: p.hash, stateJson: 'null', hasTitle: false, title: '' }
      };
      storeStates[sid] = st;
      storeOrder.push(sid);
      return st;
    }
    const oIdx = storeOrder.indexOf(sid);
    if (oIdx >= 0 && oIdx !== storeOrder.length - 1) {
      storeOrder.splice(oIdx, 1);
      storeOrder.push(sid);
    }
    if (epoch !== st.epoch) {
      // Full route swap / native clear: native registry already cleared subscribers.
      const p = parseRoute(route);
      st.epoch = epoch;
      st.seedRoute = route;
      st.activeRoute = activeRoute;
      st.hasPushed = false;
      st.pendingUnsub = [];
      st.needsSub = false;
      for (let i = 0; i < st.listeners.length; i++) st.listeners[i].active = false;
      st.listeners = [];
      dropCallback(st, false);
      st.cur = { pathname: p.pathname, search: p.search, hash: p.hash, stateJson: 'null', hasTitle: false, title: '' };
    } else if (activeRoute && st.activeRoute !== '' && activeRoute !== st.activeRoute) {
      // In-page `<Router>` switch (from one non-empty route to another) while `_aether_loc_route`
      // stays on the host deep link. Keep `st.seedRoute = route` so subsequent reads do not
      // re-seed back from `_aether_loc_route`. Transitioning `'' -> initial` preserves deep-link
      // query params when `<Router initial="/home">` mounts after the first read.
      const p = parseRoute(activeRoute);
      st.activeRoute = activeRoute;
      st.seedRoute = route;
      st.hasPushed = false;
      dropOrDefer(st, canMutate);
      st.cur = { pathname: p.pathname, search: p.search, hash: p.hash, stateJson: 'null', hasTitle: false, title: '' };
      if (st.listeners.length > 0) {
        if (canMutate) ensureSubscribed(st);
        else st.needsSub = true;
      }
    } else {
      if (activeRoute !== st.activeRoute) st.activeRoute = activeRoute;
      if (route !== st.seedRoute) {
        // Seed route updated without native clear: unsubscribe old native callback, re-subscribe if listened.
        const p = parseRoute(route);
        st.seedRoute = route;
        st.hasPushed = false;
        dropOrDefer(st, canMutate);
        st.cur = { pathname: p.pathname, search: p.search, hash: p.hash, stateJson: 'null', hasTitle: false, title: '' };
        if (st.listeners.length > 0) {
          if (canMutate) ensureSubscribed(st);
          else st.needsSub = true;
        }
      }
    }
    if (canMutate) flushPending(st);
    return st;
  }

  function mergeSearch(currentSearch, query) {
    if (!query || typeof query !== 'object') return currentSearch;
    const entries = [];
    if (currentSearch && currentSearch.charAt(0) === '?') {
      const rawPairs = currentSearch.slice(1).split('&');
      for (let i = 0; i < rawPairs.length; i++) {
        const pair = rawPairs[i];
        if (!pair) continue;
        const eq = pair.indexOf('=');
        if (eq < 0) entries.push([decodePart(pair), '']);
        else entries.push([decodePart(pair.slice(0, eq)), decodePart(pair.slice(eq + 1))]);
      }
    }
    const keys = Object.keys(query);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      const v = query[k];
      if (v === undefined) continue;
      if (v === null) {
        for (let j = entries.length - 1; j >= 0; j--) {
          if (entries[j][0] === k) entries.splice(j, 1);
        }
      } else {
        const sv = String(v);
        let replaced = false;
        for (let j = 0; j < entries.length; j++) {
          if (entries[j][0] === k) {
            if (!replaced) { entries[j][1] = sv; replaced = true; }
            else { entries.splice(j, 1); j--; }
          }
        }
        if (!replaced) entries.push([k, sv]);
      }
    }
    if (entries.length === 0) return '';
    const out = [];
    for (let i = 0; i < entries.length; i++) {
      out.push(encodePart(entries[i][0]) + '=' + encodePart(entries[i][1]));
    }
    return '?' + out.join('&');
  }

  function snapshot(c) {
    let parsed = null;
    if (c.stateJson && c.stateJson !== 'null') {
      try { parsed = JSON.parse(c.stateJson); } catch (_) { parsed = null; }
    }
    const loc = { pathname: c.pathname, search: c.search, hash: c.hash, state: parsed };
    if (c.hasTitle) loc.title = c.title;
    return loc;
  }

  function emit(st, source) {
    if (st.listeners.length === 0) return;
    const snap = st.listeners.slice();
    const c = st.cur;
    for (let i = 0; i < snap.length; i++) {
      if (!snap[i].active) continue;
      try {
        snap[i].fn(snapshot(c), { source: source });
      } catch (e) {
        if (globalThis.console && globalThis.console.error) globalThis.console.error(e);
      }
    }
  }

  function maybeUnsubscribe(st) {
    if (st.subId && st.listeners.length === 0 && !st.hasPushed) {
      dropCallback(st, true);
    }
  }

  function ensureSubscribed(st) {
    if (st.subId) return;
    const id = 'rloc_' + (++seq) + '_' + Math.random().toString(36).substring(2, 9);
    const ownerSid = st.sid;
    const ownerEpoch = st.epoch;
    st.subId = id;
    __aether_active_rloc_ids__[id] = true;
    globalThis._aether_callbacks[id] = function(success, result) {
      const live = storeStates[ownerSid];
      if (!live || live.subId !== id || live.epoch !== ownerEpoch || !success) return;
      const body = result && typeof result.body === 'string' ? result.body : '';
      if (!body) return;
      let env;
      try { env = JSON.parse(body); } catch (_) { return; }
      if (!env || typeof env !== 'object' || env.kind !== 'pop') return;
      if (typeof env.search !== 'string' || typeof env.hash !== 'string') return;
      const synced = getStoreState();
      if (synced !== live || live.subId !== id) return;
      const nextStateJson = typeof env.stateJson === 'string' && env.stateJson ? env.stateJson : 'null';
      const nextHasTitle = env.hasTitle === true;
      const nextTitle = nextHasTitle && typeof env.title === 'string' ? env.title : '';
      live.cur = {
        pathname: typeof env.pathname === 'string' ? env.pathname : live.cur.pathname,
        search: env.search,
        hash: env.hash,
        stateJson: nextStateJson,
        hasTitle: nextHasTitle,
        title: nextTitle
      };
      if (typeof env.depth === 'number' && env.depth <= 1) {
        live.hasPushed = false;
      }
      emit(live, 'pop');
      maybeUnsubscribe(live);
    };
    try {
      globalThis._aether_plugin_queue.push({
        plugin: 'router',
        method: 'locationSubscribe',
        callbackId: id,
        params: { subscriptionId: id }
      });
    } catch (e) {
      dropCallback(st, false);
      throw e;
    }
  }

  function update(opts, replace) {
    const o = opts && typeof opts === 'object' ? opts : {};
    if (o.pathname !== undefined) {
      throw new TypeError('SecurityError: same-route location update cannot change pathname');
    }
    const st = getStoreState(true);
    const base = st.cur;
    const nextSearch = o.query !== undefined ? mergeSearch(base.search, o.query) : base.search;
    let nextHash = base.hash;
    if (o.hash !== undefined) {
      if (o.hash === null || o.hash === '') nextHash = '';
      else {
        const hs = String(o.hash);
        nextHash = hs === '#' ? '' : (hs.charAt(0) === '#' ? hs : '#' + hs);
      }
    }
    let nextStateJson;
    if (o.state === undefined) {
      nextStateJson = replace ? base.stateJson : 'null';
    } else if (o.state === null) {
      nextStateJson = 'null';
    } else {
      const raw = __aether_canonical_json__(o.state);
      if (raw === undefined) {
        throw new TypeError('Location state must be JSON-serializable');
      }
      if (raw.length > MAX_STATE) throw new RangeError('Location state exceeds 262144 bytes');
      nextStateJson = raw;
    }
    const hasTitle = o.title !== undefined && o.title !== null;
    const nextTitle = hasTitle ? String(o.title) : '';
    if (nextSearch.length > MAX_SEARCH) throw new RangeError('Location search exceeds 65536 bytes');
    if (nextHash.length > MAX_HASH) throw new RangeError('Location hash exceeds 65536 bytes');
    if (hasTitle && nextTitle.length > MAX_TITLE) throw new RangeError('Location title exceeds 4096 bytes');
    if (!replace && nextSearch === base.search && nextHash === base.hash && nextStateJson === base.stateJson) {
      return;
    }
    // Validate & queue updateLocation BEFORE ensuring a subscription so a rejected
    // multi-byte UTF-8 payload never leaks an orphan `locationSubscribe`.
    globalThis._aether_plugin_queue.push({
      plugin: 'router',
      method: 'updateLocation',
      callbackId: '',
      params: {
        search: nextSearch,
        hash: nextHash,
        stateJson: nextStateJson,
        hasTitle: hasTitle,
        title: nextTitle,
        replace: !!replace
      }
    });
    if (!replace) {
      st.hasPushed = true;
      ensureSubscribed(st);
    }
    st.cur = {
      pathname: base.pathname,
      search: nextSearch,
      hash: nextHash,
      stateJson: nextStateJson,
      hasTitle: hasTitle ? true : base.hasTitle,
      title: hasTitle ? nextTitle : base.title
    };
    emit(st, replace ? 'replace' : 'push');
  }

  return {
    location: function() { return snapshot(getStoreState(false).cur); },
    pushLocation: function(opts) { update(opts, false); },
    replaceLocation: function(opts) { update(opts, true); },
    onLocationChange: function(cb) {
      if (typeof cb !== 'function') return function() {};
      const st = getStoreState(true);
      // Bound script-reachable listeners, matching the native subscriber cap.
      let activeListeners = 0;
      for (let i = 0; i < st.listeners.length; i++) {
        if (st.listeners[i].active) activeListeners++;
      }
      if (activeListeners >= MAX_LISTENERS) return function() {};
      const entry = { fn: cb, active: true };
      st.listeners.push(entry);
      try {
        ensureSubscribed(st);
      } catch (e) {
        entry.active = false;
        const i = st.listeners.indexOf(entry);
        if (i >= 0) st.listeners.splice(i, 1);
        throw e;
      }
      return function() {
        if (!entry.active) return;
        entry.active = false;
        const idx = st.listeners.indexOf(entry);
        if (idx >= 0) st.listeners.splice(idx, 1);
        maybeUnsubscribe(st);
      };
    }
  };
})());

globalThis.Aether = {
  state: new Proxy({}, {
    get(target, prop) { return typeof prop === 'symbol' ? undefined : globalThis.Aether.read(String(prop)); },
    set(target, prop, val) { if (typeof prop === 'symbol') return false; globalThis.Aether.write(String(prop), val); return true; },
    deleteProperty(target, prop) { if (typeof prop === 'symbol') return false; globalThis.Aether.write(String(prop), null); return true; }
  }),
  // Published onto by compiled screen modules; deliberately left unfrozen.
  helpers: {},
  storage: new Proxy({}, {
    get(target, prop) { return typeof prop === 'symbol' ? undefined : globalThis.Aether.read('storage.' + String(prop)); },
    set(target, prop, val) { if (typeof prop === 'symbol') return false; globalThis.Aether.write('storage.' + String(prop), val); return true; },
    deleteProperty(target, prop) { if (typeof prop === 'symbol') return false; globalThis.Aether.write('storage.' + String(prop), null); return true; }
  }),
  session: new Proxy({}, {
    get(target, prop) { return typeof prop === 'symbol' ? undefined : globalThis.Aether.read('session.' + String(prop)); },
    set(target, prop, val) { if (typeof prop === 'symbol') return false; globalThis.Aether.write('session.' + String(prop), val); return true; },
    deleteProperty(target, prop) { if (typeof prop === 'symbol') return false; globalThis.Aether.write('session.' + String(prop), null); return true; }
  }),
  http: {
    get: function(url) { return globalThis.fetch(url).then(function(r) { return r.text(); }); },
    post: function(url, body) { return globalThis.fetch(url, {method: 'POST', body: body}).then(function(r) { return r.text(); }); }
  },
  router: {
    push: function(path, options) {
      var transition = (options && options.transition) || '';
      globalThis._aether_plugin_queue.push({plugin: 'router', method: 'push', callbackId: '', params: {path: path, transition: transition}});
    },
    replace: function(path, options) {
      var transition = (options && options.transition) || '';
      globalThis._aether_plugin_queue.push({plugin: 'router', method: 'replace', callbackId: '', params: {path: path, transition: transition}});
    },
    back: function() {
      globalThis._aether_plugin_queue.push({plugin: 'router', method: 'pop', callbackId: '', params: {}});
    },
    pop: function() {
      globalThis._aether_plugin_queue.push({plugin: 'router', method: 'pop', callbackId: '', params: {}});
    },
    reload: function() {
      globalThis._aether_plugin_queue.push({plugin: 'router', method: 'reload', callbackId: '', params: {}});
    },
    location: function() { return __aether_router_loc__.location(); },
    pushLocation: function(opts) { __aether_router_loc__.pushLocation(opts); },
    replaceLocation: function(opts) { __aether_router_loc__.replaceLocation(opts); },
    onLocationChange: function(cb) { return __aether_router_loc__.onLocationChange(cb); }
  },
  onHostEvent: function(type, handler) { return __aether_host_events__.on(type, handler); },
  refresh: function() {
    globalThis._aether_plugin_queue.push({plugin: 'system', method: 'refresh', callbackId: '', params: {}});
  },
  subscribe: function(channels, options) {
    return __aether_sse__.subscribe(channels, options);
  },
  unsubscribe: function(subscriptionKey) {
    __aether_sse__.unsubscribe(subscriptionKey);
  },
  unsubscribeAll: function() {
    __aether_sse__.unsubscribeAll();
  },
  sys: {
    get theme() {
      const direct = __aether_read_value__('sys.theme') || __aether_read_value__('sys.colorScheme');
      if (direct) return direct;
      const hc = __aether_read_value__('mcp.hostContext');
      if (hc && (hc.theme === 'dark' || hc.theme === 'light')) return hc.theme;
      return 'light';
    },
    get colorScheme() {
      const direct = __aether_read_value__('sys.colorScheme') || __aether_read_value__('sys.theme');
      if (direct) return direct;
      const hc = __aether_read_value__('mcp.hostContext');
      if (hc && (hc.theme === 'dark' || hc.theme === 'light')) return hc.theme;
      return 'light';
    },
    get fontScale() { return parseFloat(__aether_read_value__('sys.fontScale') || '1.0'); },
    get viewportWidth() { return parseFloat(__aether_read_value__('sys.viewportWidth') || '0'); },
    get viewportHeight() { return parseFloat(__aether_read_value__('sys.viewportHeight') || '0'); },
    get platform() { return __aether_read_value__('sys.platform') || 'mobile'; },
    get os() { return __aether_read_value__('sys.os') || __aether_read_value__('sys.platform') || 'mobile'; },
    get locale() { return __aether_read_value__('sys.locale') || 'en'; },
    get dir() { return __aether_read_value__('sys.dir') || 'ltr'; },
    get deviceLocale() { return __aether_read_value__('sys.deviceLocale') || __aether_read_value__('sys.locale') || 'en'; },
    auth: Object.freeze({
      get status() { return __aether_read_value__('sys.auth.status') || 'unknown'; },
      get account() { const v = __aether_read_value__('sys.auth.account'); return v === undefined ? null : v; },
      get accounts() { const v = __aether_read_value__('sys.auth.accounts'); return Array.isArray(v) ? v : []; }
    }),
    notifications: Object.freeze({
      get permission() { return __aether_read_value__('sys.notifications.permission') || 'default'; },
      get registered() { return Boolean(__aether_read_value__('sys.notifications.registered')); }
    })
  },
  i18n: {
    get language() { return __aether_read_value__('sys.locale') || 'en'; },
    get resolvedLanguage() { return __aether_read_value__('sys.locale') || 'en'; },
    t: function(key, params) {
      return __aether_format_message__(key, params);
    },
    exists: function(key) {
      return __aether_message_exists__(key);
    },
    dir: function(lng) {
      if (lng === undefined || lng === null || String(lng).trim() === '') {
        return __aether_read_value__('sys.dir') === 'rtl' ? 'rtl' : 'ltr';
      }
      return __aether_locale_direction__(String(lng).trim());
    },
    changeLanguage: function(lng) {
      const raw = (lng === undefined || lng === null) ? '' : String(lng).trim();
      const tag = raw === '' ? '' : __aether_canonical_locale__(raw);
      if (raw !== '' && tag === '') {
        return Promise.resolve(globalThis.Aether.i18n.language);
      }
      return new Promise(function(resolve) {
        const id = 'i18n_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function() {
          resolve(tag || globalThis.Aether.i18n.language);
        };
        globalThis._aether_plugin_queue.push({
          plugin: 'i18n',
          method: 'setLocale',
          callbackId: id,
          params: { locale: tag }
        });
      });
    }
  },
  camera: {
    capturePhoto: function(options) {
      return new Promise(function(resolve, reject) {
        const id = 'cb_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (typeof options === 'function') { options(success, result); }
          if (success) { resolve((result && result.dataUrl) || result || ''); }
          else { reject(new Error((result && result.error) || 'Camera error')); }
        };
        globalThis._aether_plugin_queue.push({plugin: 'camera', method: 'takePhoto', callbackId: id, params: {}});
      });
    },
    pickImage: function(options) {
      return new Promise(function(resolve, reject) {
        const id = 'cb_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (typeof options === 'function') { options(success, result); }
          if (success) { resolve((result && result.dataUrl) || result || ''); }
          else { reject(new Error((result && result.error) || 'Camera error')); }
        };
        globalThis._aether_plugin_queue.push({plugin: 'camera', method: 'pickImage', callbackId: id, params: {}});
      });
    },
    scanQrCode: function(options) {
      return new Promise(function(resolve, reject) {
        const id = 'cb_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (typeof options === 'function') { options(success, result); }
          if (success) { resolve((result && result.code) || (result && result.text) || result || ''); }
          else { reject(new Error((result && result.error) || 'Camera error')); }
        };
        globalThis._aether_plugin_queue.push({plugin: 'camera', method: 'scanQrCode', callbackId: id, params: {}});
      });
    },
    takePhoto: function(callback) {
      const id = 'cb_' + Math.random().toString(36).substring(2, 9);
      globalThis._aether_callbacks[id] = callback;
      globalThis._aether_plugin_queue.push({plugin: 'camera', method: 'takePhoto', callbackId: id, params: {}});
    }
  },
  location: {
    getCurrentLocation: function(callback) {
      const id = 'cb_' + Math.random().toString(36).substring(2, 9);
      globalThis._aether_callbacks[id] = callback;
      globalThis._aether_plugin_queue.push({plugin: 'location', method: 'getCurrentLocation', callbackId: id, params: {}});
    }
  },
  biometrics: {
    authenticate: function(callback) {
      const id = 'cb_' + Math.random().toString(36).substring(2, 9);
      globalThis._aether_callbacks[id] = callback;
      globalThis._aether_plugin_queue.push({plugin: 'biometrics', method: 'authenticate', callbackId: id, params: {}});
    }
  },
  openUrl: function(url) {
    globalThis._aether_plugin_queue.push({plugin: 'open_url', method: 'open', callbackId: '', params: {url: url}});
  },
  device: {
    showFilePicker: function(options) {
      const wantsHandles = Boolean(options && typeof options === 'object' && options.returnHandles);
      return new Promise(function(resolve, reject) {
        const id = 'cb_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (!success) { reject(result); return; }
          if (wantsHandles) {
            try {
              const raw = result && typeof result.body === 'string' ? (result.body || '[]') : '[]';
              resolve(JSON.parse(raw));
            } catch (err) {
              reject(err);
            }
            return;
          }
          resolve(result);
        };
        globalThis._aether_plugin_queue.push({
          plugin: 'device',
          method: 'showFilePicker',
          callbackId: id,
          params: options || {}
        });
      });
    }
  },
  haptics: function(type, options) {
    var opts = options || {};
    globalThis._aether_plugin_queue.push({
      plugin: 'haptic',
      method: 'trigger',
      callbackId: '',
      params: { type: type || 'impact', intensity: opts.intensity, durationMs: opts.durationMs }
    });
  },
  share: function(options) {
    globalThis._aether_plugin_queue.push({plugin: 'share', method: 'send', callbackId: '', params: options || {}});
  },
  clipboard: {
    writeText: function(text) {
      globalThis._aether_plugin_queue.push({plugin: 'clipboard', method: 'writeText', callbackId: '', params: { text: text }});
    },
    readText: function(callback) {
      return new Promise(function(resolve, reject) {
        const id = 'clip_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          const text = (result && result.text) || '';
          if (typeof callback === 'function') { callback(text); }
          if (success) { resolve(text); } else { reject(new Error((result && result.error) || 'Clipboard error')); }
        };
        globalThis._aether_plugin_queue.push({plugin: 'clipboard', method: 'readText', callbackId: id, params: {}});
      });
    }
  },
  focus: function(targetId) {
    globalThis._aether_plugin_queue.push({plugin: 'focus', method: 'request', callbackId: '', params: { targetId: targetId }});
  },
  dialog: {
    show: function(title, message, buttons) {
      globalThis._aether_plugin_queue.push({plugin: 'dialog', method: 'show', callbackId: '', params: { title: title, message: message, buttons: buttons || [] }});
    }
  },
  auth: {
    get status() { return __aether_read_value__('sys.auth.status') || 'unknown'; },
    get account() { const v = __aether_read_value__('sys.auth.account'); return v === undefined ? null : v; },
    get accounts() { const v = __aether_read_value__('sys.auth.accounts'); return Array.isArray(v) ? v : []; },
    signIn: function(hintOrOpts, maybeOpts) {
      return new Promise(function(resolve, reject) {
        const id = 'auth_' + Math.random().toString(36).substring(2, 9);
        const hint = typeof hintOrOpts === 'string' ? hintOrOpts : (hintOrOpts && (hintOrOpts.hint || hintOrOpts.loginHint)) || '';
        const opts = (typeof hintOrOpts === 'object' && hintOrOpts) ? hintOrOpts : (maybeOpts || {});
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'auth', method: 'signIn', callbackId: id, params: {loginHint: String(hint)}});
      });
    },
    signOut: function(opts) {
      return new Promise(function(resolve, reject) {
        const id = 'auth_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'auth', method: 'signOut', callbackId: id, params: {}});
      });
    },
    switchAccount: function(idOrOpts, maybeOpts) {
      return new Promise(function(resolve, reject) {
        const id = 'auth_' + Math.random().toString(36).substring(2, 9);
        const accountId = typeof idOrOpts === 'string' ? idOrOpts : (idOrOpts && idOrOpts.accountId) || '';
        const opts = (typeof idOrOpts === 'object' && idOrOpts) ? idOrOpts : (maybeOpts || {});
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'auth', method: 'switchAccount', callbackId: id, params: {accountId: String(accountId)}});
      });
    },
    refresh: function(opts) {
      return new Promise(function(resolve, reject) {
        const id = 'auth_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'auth', method: 'refresh', callbackId: id, params: {}});
      });
    }
  },
  notifications: {
    get permission() { return __aether_read_value__('sys.notifications.permission') || 'default'; },
    get registered() { return Boolean(__aether_read_value__('sys.notifications.registered')); },
    requestPermission: function(opts) {
      return new Promise(function(resolve, reject) {
        const id = 'notif_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'notifications', method: 'requestPermission', callbackId: id, params: {}});
      });
    },
    register: function(opts) {
      return new Promise(function(resolve, reject) {
        const id = 'notif_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'notifications', method: 'register', callbackId: id, params: {}});
      });
    },
    unregister: function(opts) {
      return new Promise(function(resolve, reject) {
        const id = 'notif_' + Math.random().toString(36).substring(2, 9);
        globalThis._aether_callbacks[id] = function(success, result) {
          if (success) { if (opts && typeof opts.onSuccess === 'function') opts.onSuccess(); resolve(); }
          else {
            const err = { error: (result && result.error) || 'failed', message: (result && result.error) || 'failed' };
            if (opts && typeof opts.onError === 'function') { opts.onError(err); resolve(); }
            else { reject(err); }
          }
        };
        globalThis._aether_plugin_queue.push({plugin: 'notifications', method: 'unregister', callbackId: id, params: {}});
      });
    }
  }
};

// The script tier's store contract -- `Aether.read`, `Aether.write`,
// `Aether.ref` (compilers/jsx, plan item 4.4). A compiled script module or
// handler payload spells every state read as `Aether.read("k")`, every write
// as `Aether.write("k", v)` and every `useRef` binding as `Aether.ref("id")`,
// and each executor of that text defines the three against its own store:
// this engine here, and on the web the main window (client/web/runtime/src/
// aether.ts) and the sandbox iframe (client/web/runtime/src/plugins/
// sandbox.ts). Keep the three in step.
//
// `StateStore` holds strings, flat, alongside an optional parsed JSON cache
// (`parsed_json_cache`) so `Aether.read` and `globalThis.input` return an
// opaque `JsData`-backed `AetherNativeView` proxy in O(1) without eager
// JS-side `JSON.parse` object graph allocation.
(function() {
  const Aether = globalThis.Aether;
  // `sys.*` reads the flat state key, then the `Aether.sys` object, whose
  // getters supply the platform defaults.
  Aether.read = function(key) {
    key = String(key);
    const value = __aether_read_value__(key);
    if (value === undefined && key === 'sys') return Aether.sys;
    if (value === undefined && key.startsWith('sys.')) return Aether.sys[key.slice(4)];
    return value;
  };
  // `value` may be an updater of the current value, as a `useState` setter
  // accepts. Returns the value written. An untrusted namespace's writes are
  // confined by `native_write_value` (`confine_state_key`) as every write is.
  Aether.write = function(key, value) {
    key = String(key);
    const next = typeof value === 'function' ? value(Aether.read(key)) : value;
    __aether_write_value__(key, next);
    return next;
  };
  Aether.getEntity = function(entityType, id) {
    return __aether_get_entity__(String(entityType || ''), id !== undefined && id !== null ? String(id) : '');
  };
  Aether.formatNumber = function(value, optionsOrLocale, maybeOptions) {
    return __aether_format_number__(value, optionsOrLocale, maybeOptions);
  };
  Aether.parseNumber = function(value, optionsOrLocale) {
    return __aether_parse_number__(value, optionsOrLocale);
  };
  Aether.formatDateTime = function(ts, optionsOrLocale, maybeOptions) {
    return __aether_format_date_time__(ts, optionsOrLocale, maybeOptions);
  };
  Aether.formatRelativeTime = function(value, unit, options) {
    return __aether_format_relative_time__(value, unit, options);
  };
  Aether.formatList = function(items, options) {
    return __aether_format_list__(items, options);
  };
  Aether.formatMessage = function(key, params) {
    return __aether_format_message__(key, params);
  };
  Aether.toFixed = function(value, digits) {
    return __aether_to_fixed__(value, digits);
  };
  globalThis.formatNumber = Aether.formatNumber;
  globalThis.parseNumber = Aether.parseNumber;
  globalThis.formatDateTime = Aether.formatDateTime;
  globalThis.formatRelativeTime = Aether.formatRelativeTime;
  globalThis.formatList = Aether.formatList;
  globalThis.formatMessage = Aether.formatMessage;
  globalThis.toFixed = Aether.toFixed;
  globalThis.i18n = Aether.i18n;
  // Mirrors `window.useTranslation` in client/web/runtime/src/sandbox_runner.ts:
  // the namespace is a string or `ns[0]`, `options.keyPrefix` prefixes the key,
  // and `ns:key` is normalized by the shared Rust walker (`translation:` -> bare).
  globalThis.useTranslation = function(ns, options) {
    const nsRaw = typeof ns === 'string' ? ns : (Array.isArray(ns) && typeof ns[0] === 'string' ? ns[0] : '');
    const nsPrefix = nsRaw.trim();
    const keyPrefix = (options && typeof options === 'object' && typeof options.keyPrefix === 'string')
      ? options.keyPrefix.trim() : '';
    const tFn = function(key, params) {
      let k = String(key == null ? '' : key);
      if (keyPrefix && k.indexOf(':') === -1) k = keyPrefix + '.' + k;
      if (nsPrefix && k.indexOf(':') === -1) k = nsPrefix + ':' + k;
      return Aether.formatMessage(k, params);
    };
    return { t: tFn, i18n: Aether.i18n, ready: true };
  };
  globalThis.useAuth = function() {
    return Aether.auth;
  };
  globalThis.useNotifications = function() {
    return Aether.notifications;
  };
  // A `useRef` binding as a handle on the node the id names: `{ current }`
  // with the element methods the web sandbox's handle has (its
  // `SANDBOX_NODE_METHODS`). `focus` and `select` are the `focus` plugin the
  // shells run as a FocusNode command; `blur`, `click` and `scrollIntoView`
  // are queued on a `node` plugin, which a shell answers as unsupported
  // until it serves them. There is no query for whether the node is
  // mounted, so `current` is never `null` here; a call on an absent node is
  // dropped by the shell.
  const focusCall = function(id, selectAll) {
    globalThis._aether_plugin_queue.push({ plugin: 'focus', method: 'request', callbackId: '', params: selectAll ? { targetId: id, selectAll: true } : { targetId: id } });
  };
  const nodeCall = function(id, method, options) {
    var params = Object.assign({}, options || {}, { targetId: id });
    globalThis._aether_plugin_queue.push({ plugin: 'node', method: method, callbackId: '', params: params });
  };
  Aether.ref = function(id) {
    const target = String(id);
    return { current: {
      id: target,
      focus: function() { focusCall(target, false); },
      select: function() { focusCall(target, true); },
      blur: function() { nodeCall(target, 'blur', {}); },
      click: function() { nodeCall(target, 'click', {}); },
      scrollIntoView: function(options) { nodeCall(target, 'scrollIntoView', options || {}); }
    } };
  };

  // SEP-1865 MCP App guest bridge (`Aether.mcpApp`), matching
  // `createMcpAppApi` in client/web/runtime/src/plugins/mcp_app_guest.ts.
  let _mcpStopped = false;
  const _mcpTeardownHandlers = [];
  const _mcpPending = Object.create(null);
  function makeMcpError(message, code, data) {
    const err = new Error(String(message || 'MCP host error'));
    err.name = 'McpAppError';
    err.code = typeof code === 'number' ? code : -32000;
    if (data !== undefined) err.data = data;
    return err;
  }
  function isMcpActive() {
    return !_mcpStopped && __aether_read_value__('mcp.active') === true;
  }
  function isArrayLike(val) {
    if (Array.isArray(val)) return true;
    if (!val || typeof val !== 'object') return false;
    const len = val.length;
    return typeof len === 'number' && isFinite(len) && len >= 0 && Math.floor(len) === len
      && Object.prototype.toString.call(val) === '[object Array]';
  }
  function isPlainObj(val) {
    return !!val && typeof val === 'object' && !isArrayLike(val);
  }
  function sendMcpRequest(method, params) {
    if (_mcpStopped) {
      return Promise.reject(makeMcpError('The MCP App was torn down', -32000));
    }
    if (__aether_read_value__('mcp.active') !== true) {
      return Promise.reject(makeMcpError('This page is not running as an MCP App', -32000));
    }
    const cbId = __aether_mcp_app_call__(method, params || {}, true);
    if (!cbId) {
      return Promise.reject(makeMcpError('MCP request dropped by runtime limits', -32000));
    }
    return new Promise(function(resolve, reject) {
      _mcpPending[cbId] = reject;
      globalThis._aether_callbacks[cbId] = function(success, res) {
        delete _mcpPending[cbId];
        if (!success) {
          reject(makeMcpError((res && res.error) || 'MCP host error', -32000));
          return;
        }
        let msg = null;
        try {
          msg = __aether_parse_json_view__(String((res && res.body) || '{}'));
        } catch (_) {
          reject(makeMcpError('Invalid JSON-RPC reply from MCP host', -32700));
          return;
        }
        if (msg && msg.error !== undefined && msg.error !== null) {
          const errObj = msg.error;
          reject(makeMcpError(
            (errObj && errObj.message) || 'MCP host error',
            errObj && typeof errObj.code === 'number' ? errObj.code : -32000,
            errObj ? errObj.data : undefined
          ));
          return;
        }
        resolve(msg && msg.result !== undefined ? msg.result : {});
      };
    });
  }
  Aether.mcpApp = {
    get isActive() { return isMcpActive(); },
    get hostContext() {
      const v = __aether_read_value__('mcp.hostContext');
      return v === undefined ? null : v;
    },
    callTool: function(name, args) {
      if (typeof name !== 'string' || !name) {
        return Promise.reject(makeMcpError('callTool: a tool name is required', -32602));
      }
      const cleanArgs = args === undefined || args === null ? {} : args;
      if (!isPlainObj(cleanArgs)) {
        return Promise.reject(makeMcpError('callTool: arguments must be an object', -32602));
      }
      return sendMcpRequest('tools/call', { name: name, arguments: cleanArgs });
    },
    sendMessage: function(content) {
      let blocks;
      if (typeof content === 'string') {
        blocks = [{ type: 'text', text: content }];
      } else if (Array.isArray(content) || isArrayLike(content)) {
        blocks = content;
      } else {
        return Promise.reject(
          makeMcpError('sendMessage: content must be text or content blocks', -32602)
        );
      }
      return sendMcpRequest('ui/message', { role: 'user', content: blocks });
    },
    updateModelContext: function(ctx) {
      let params;
      if (typeof ctx === 'string') {
        params = { content: [{ type: 'text', text: ctx }] };
      } else if (isPlainObj(ctx)) {
        params = ctx;
      } else {
        return Promise.reject(
          makeMcpError('updateModelContext: expected text or {content, structuredContent}', -32602)
        );
      }
      return sendMcpRequest('ui/update-model-context', params);
    },
    requestDisplayMode: function(mode) {
      if (mode !== 'inline' && mode !== 'fullscreen' && mode !== 'pip') {
        return Promise.reject(
          makeMcpError('requestDisplayMode: unknown mode ' + JSON.stringify(mode), -32602)
        );
      }
      return sendMcpRequest('ui/request-display-mode', { mode: mode });
    },
    openLink: function(url) {
      const raw = String(url == null ? '' : url).trim();
      const schemeMatch = /^([A-Za-z][A-Za-z0-9+.-]*:)(.*)$/.exec(raw);
      if (!schemeMatch || /[\u0000-\u001f\u007f\s]/.test(raw)) {
        return Promise.reject(makeMcpError('openLink: not an absolute URL', -32602));
      }
      const proto = schemeMatch[1].toLowerCase();
      const rest = schemeMatch[2];
      if (proto === 'http:' || proto === 'https:') {
        if (!/^\/\/[^/?#]+/.test(rest)) {
          return Promise.reject(makeMcpError('openLink: not an absolute URL', -32602));
        }
      } else if (proto === 'mailto:' || proto === 'tel:') {
        if (!rest) {
          return Promise.reject(makeMcpError('openLink: not an absolute URL', -32602));
        }
      } else {
        return Promise.reject(makeMcpError('openLink: ' + proto + ' URLs are not allowed', -32602));
      }
      return sendMcpRequest('ui/open-link', { url: raw });
    },
    downloadFile: function(contents) {
      if (!Array.isArray(contents) && !isArrayLike(contents)) {
        return Promise.reject(makeMcpError('downloadFile: contents must be an array', -32602));
      }
      return sendMcpRequest('ui/download-file', { contents: contents });
    },
    requestTeardown: function() {
      if (!isMcpActive()) return;
      __aether_mcp_app_call__('ui/notifications/request-teardown', {}, false);
    },
    onTeardown: function(fn) {
      if (typeof fn !== 'function' || !isMcpActive()) {
        return function() { return false; };
      }
      if (_mcpTeardownHandlers.indexOf(fn) === -1) {
        _mcpTeardownHandlers.push(fn);
      }
      return function() {
        const idx = _mcpTeardownHandlers.indexOf(fn);
        if (idx === -1) return false;
        _mcpTeardownHandlers.splice(idx, 1);
        return true;
      };
    }
  };
  let _hostCallSeq = 0;
  function makeHostError(message) {
    const msg = String(message || 'Host function error');
    const err = new Error(msg);
    if (msg.indexOf('SecurityError:') === 0) err.name = 'SecurityError';
    return err;
  }
  Aether.host = function(functionId, args) {
    let id;
    let cleanArgs;
    let isMcp;
    try {
      id = String(functionId == null ? '' : functionId);
      cleanArgs = (args && typeof args === 'object' && !Array.isArray(args)) ? args : {};
      isMcp = isMcpActive();
      if (id === 'callTool' && isMcp) {
        return Promise.resolve(Aether.mcpApp.callTool(cleanArgs.name, cleanArgs.arguments));
      }
    } catch (err) {
      return Promise.reject(err);
    }
    if (isMcp) {
      return Promise.reject(makeHostError('SecurityError: Aether.host is blocked inside MCP App guests'));
    }
    if (!id) {
      return Promise.reject(makeHostError('Aether.host: functionId must not be empty'));
    }
    if (id.length > 256) {
      return Promise.reject(makeHostError('Aether.host: functionId exceeds maximum length of 256 bytes'));
    }
    return new Promise(function(resolve, reject) {
      const cbId = 'host_' + (++_hostCallSeq) + '_' + Math.random().toString(36).substring(2, 9);
      globalThis._aether_callbacks[cbId] = function(success, result) {
        if (!success) {
          reject(makeHostError(result && result.error ? result.error : 'Host function error'));
          return;
        }
        if (!result || result.handled === false) {
          resolve(undefined);
          return;
        }
        const raw = typeof result.resultJson === 'string' ? result.resultJson : '';
        if (!raw) {
          resolve(undefined);
          return;
        }
        try {
          const parsed = __aether_parse_json_view__(raw);
          resolve(parsed === null ? undefined : parsed);
        } catch (err) {
          reject(err);
        }
      };
      try {
        globalThis._aether_plugin_queue.push({
          plugin: 'host',
          method: 'invoke',
          callbackId: cbId,
          params: { functionId: id, args: cleanArgs }
        });
      } catch (err) {
        delete globalThis._aether_callbacks[cbId];
        reject(err);
      }
    });
  };
  let _secSeq = 0;
  function makeSecureStorageError(message) {
    const msg = String(message || 'Secure storage error');
    const err = new Error(msg);
    if (msg.indexOf('SecurityError:') === 0) err.name = 'SecurityError';
    return err;
  }
  function callSecureStorage(method, params, expectBool) {
    if (isMcpActive()) {
      return Promise.reject(
        makeSecureStorageError('SecurityError: Aether.secureStorage is only available on trusted routes')
      );
    }
    return new Promise(function(resolve, reject) {
      const cbId = 'sec_' + (++_secSeq) + '_' + Math.random().toString(36).substring(2, 9);
      globalThis._aether_callbacks[cbId] = function(success, result) {
        if (!success) {
          reject(makeSecureStorageError(result && result.error ? result.error : 'Secure storage error'));
          return;
        }
        resolve(expectBool ? Boolean(result && result.body === 'true') : undefined);
      };
      try {
        globalThis._aether_plugin_queue.push({
          plugin: 'secureStorage',
          method: method,
          callbackId: cbId,
          params: params
        });
      } catch (err) {
        delete globalThis._aether_callbacks[cbId];
        reject(makeSecureStorageError(err && err.name === 'SecurityError' ? err.message : 'Secure storage call failed'));
      }
    });
  }
  Aether.secureStorage = Object.freeze({
    set: function(key, value, options) {
      let allowedHosts;
      try {
        if (typeof key !== 'string' || typeof value !== 'string') {
          return Promise.reject(new TypeError('Aether.secureStorage.set: key and value must be strings'));
        }
        if (!options || typeof options !== 'object' || !Array.isArray(options.allowedHosts)) {
          return Promise.reject(new TypeError('Aether.secureStorage.set: options.allowedHosts must be an array'));
        }
        allowedHosts = options.allowedHosts.slice();
      } catch (err) {
        return Promise.reject(makeSecureStorageError('Aether.secureStorage.set: invalid arguments'));
      }
      return callSecureStorage('set', { key: key, value: value, allowedHosts: allowedHosts }, false);
    },
    has: function(key) {
      if (typeof key !== 'string') {
        return Promise.reject(new TypeError('Aether.secureStorage.has: key must be a string'));
      }
      return callSecureStorage('has', { key: key }, true);
    },
    remove: function(key) {
      if (typeof key !== 'string') {
        return Promise.reject(new TypeError('Aether.secureStorage.remove: key must be a string'));
      }
      return callSecureStorage('remove', { key: key }, false);
    }
  });
  let _blobSeq = 0;
  function makeBlobError(message) {
    const msg = String(message || 'Blob error');
    const err = new Error(msg);
    if (msg.indexOf('SecurityError:') === 0) err.name = 'SecurityError';
    return err;
  }
  function callBlobs(method, blobId, mode) {
    if (typeof blobId !== 'string') {
      return Promise.reject(new TypeError('Aether.blobs.' + method + ': blobId must be a string'));
    }
    if (isMcpActive()) {
      return Promise.reject(
        makeBlobError('SecurityError: Aether.blobs is only available on trusted routes')
      );
    }
    return new Promise(function(resolve, reject) {
      const cbId = 'blob_' + (++_blobSeq) + '_' + Math.random().toString(36).substring(2, 9);
      globalThis._aether_callbacks[cbId] = function(success, result) {
        if (!success) {
          reject(makeBlobError(result && result.error ? result.error : 'Blob error'));
          return;
        }
        const body = result && typeof result.body === 'string' ? result.body : '';
        if (mode === 'json') {
          if (!body || body === 'null') { resolve(null); return; }
          try { resolve(JSON.parse(body)); } catch (err) { reject(err); }
        } else if (mode === 'url') {
          resolve(body ? body : null);
        } else {
          resolve(undefined);
        }
      };
      try {
        globalThis._aether_plugin_queue.push({
          plugin: 'blobs',
          method: method,
          callbackId: cbId,
          params: { blobId: blobId }
        });
      } catch (err) {
        delete globalThis._aether_callbacks[cbId];
        reject(makeBlobError(err && err.message ? err.message : 'Blob call failed'));
      }
    });
  }
  Aether.blobs = Object.freeze({
    stat: function(blobId) { return callBlobs('stat', blobId, 'json'); },
    release: function(blobId) { return callBlobs('release', blobId, 'void'); },
    url: function(blobId) { return callBlobs('url', blobId, 'url'); }
  });
  globalThis.__aether_invoke_mcp_teardown__ = function() {
    if (_mcpStopped) return;
    const handlers = _mcpTeardownHandlers.slice();
    _mcpTeardownHandlers.length = 0;
    for (let i = 0; i < handlers.length; i++) {
      try {
        const p = handlers[i]();
        if (p && typeof p.catch === 'function') {
          p.catch(function(err) {
            if (globalThis.console && globalThis.console.warn) {
              globalThis.console.warn('[Aether MCP App] teardown callback failed:', err);
            }
          });
        }
      } catch (err) {
        if (globalThis.console && globalThis.console.warn) {
          globalThis.console.warn('[Aether MCP App] teardown callback failed:', err);
        }
      }
    }
    _mcpStopped = true;
    const ids = Object.keys(_mcpPending);
    for (let j = 0; j < ids.length; j++) {
      const id = ids[j];
      const rej = _mcpPending[id];
      delete _mcpPending[id];
      delete globalThis._aether_callbacks[id];
      if (typeof rej === 'function') {
        try { rej(makeMcpError('The MCP App was torn down', -32000)); } catch (_) {}
      }
    }
  };
})();
globalThis.aether = globalThis.Aether;

(function() {
  const _intervals = Object.create(null);
  let _intervalSeq = 0;
  let _timerSeq = 0;
  function nextTimerId() {
    return 'timer_' + (++_timerSeq) + '_' + Math.random().toString(36).substring(2, 9);
  }
  function normalizeDelay(delayMs) {
    const n = Number(delayMs);
    return typeof n === 'number' && isFinite(n) && n > 0 ? n : 0;
  }
  function scheduleNext(intervalId) {
    const entry = _intervals[intervalId];
    if (!entry || entry.cleared) return;
    const timerId = nextTimerId();
    entry.timerId = timerId;
    globalThis._aether_callbacks[timerId] = function(success, result) {
      const current = _intervals[intervalId];
      if (!current || current.cleared || current.timerId !== timerId) return;
      current.timerId = '';
      if (success) {
        try {
          current.callback();
        } catch (e) {
          if (globalThis.console && globalThis.console.error) {
            globalThis.console.error(e);
          }
        }
        if (!current.cleared && _intervals[intervalId] === current) {
          scheduleNext(intervalId);
        }
      } else {
        delete _intervals[intervalId];
      }
    };
    globalThis._aether_plugin_queue.push({
      plugin: 'timer',
      method: 'setTimeout',
      callbackId: timerId,
      params: { delayMs: entry.delayMs }
    });
  }
  globalThis.setTimeout = function(callback, delayMs) {
    const id = nextTimerId();
    globalThis._aether_callbacks[id] = function(success, result) {
      if (success && typeof callback === 'function') { callback(); }
    };
    globalThis._aether_plugin_queue.push({
      plugin: 'timer',
      method: 'setTimeout',
      callbackId: id,
      params: { delayMs: normalizeDelay(delayMs) }
    });
    return id;
  };
  globalThis.clearTimeout = function(id) {
    if (!id) return;
    delete globalThis._aether_callbacks[id];
    globalThis._aether_plugin_queue.push({
      plugin: 'timer',
      method: 'clearTimeout',
      callbackId: '',
      params: { timerId: id }
    });
  };
  globalThis.setInterval = function(callback, delayMs) {
    if (typeof callback !== 'function') {
      throw new TypeError('setInterval callback must be a function');
    }
    const id = 'interval_' + (++_intervalSeq) + '_' + Math.random().toString(36).substring(2, 9);
    _intervals[id] = {
      callback: callback,
      delayMs: normalizeDelay(delayMs),
      timerId: '',
      cleared: false
    };
    scheduleNext(id);
    return id;
  };
  globalThis.clearInterval = function(id) {
    if (!id) return;
    const entry = _intervals[id];
    if (entry) {
      entry.cleared = true;
      delete _intervals[id];
      if (entry.timerId) {
        delete globalThis._aether_callbacks[entry.timerId];
        globalThis._aether_plugin_queue.push({
          plugin: 'timer',
          method: 'clearTimeout',
          callbackId: '',
          params: { timerId: entry.timerId }
        });
      }
    }
    delete globalThis._aether_callbacks[id];
  };
})();
(function() {
  function makeNamedError(name, message) {
    const err = new Error(String(message));
    err.name = name;
    return err;
  }
  function defaultAbortReason(reason) {
    return reason !== undefined ? reason : makeNamedError('AbortError', 'The operation was aborted.');
  }
  function AbortSignal() {
    throw new TypeError('Illegal constructor');
  }
  function createAbortSignal() {
    const sig = Object.create(AbortSignal.prototype);
    sig._aborted = false;
    sig._reason = undefined;
    sig._listeners = [];
    sig.onabort = null;
    return sig;
  }
  Object.defineProperty(AbortSignal.prototype, 'aborted', {
    get: function() { return Boolean(this._aborted); },
    enumerable: true
  });
  Object.defineProperty(AbortSignal.prototype, 'reason', {
    get: function() { return this._reason; },
    enumerable: true
  });
  AbortSignal.prototype.throwIfAborted = function() {
    if (this._aborted) throw this._reason;
  };
  AbortSignal.prototype.addEventListener = function(type, fn, opts) {
    if (type !== 'abort' || typeof fn !== 'function' || this._aborted) return;
    for (let i = 0; i < this._listeners.length; i++) {
      if (this._listeners[i].fn === fn) return;
    }
    this._listeners.push({ fn: fn, once: Boolean(opts && opts.once) });
  };
  AbortSignal.prototype.removeEventListener = function(type, fn) {
    if (type !== 'abort' || typeof fn !== 'function') return;
    for (let i = this._listeners.length - 1; i >= 0; i--) {
      if (this._listeners[i].fn === fn) this._listeners.splice(i, 1);
    }
  };
  function fireAbort(sig, reason) {
    if (sig._aborted) return;
    sig._aborted = true;
    sig._reason = defaultAbortReason(reason);
    const ev = { type: 'abort', target: sig };
    const listeners = sig._listeners.slice();
    sig._listeners.length = 0;
    if (typeof sig.onabort === 'function') {
      try { sig.onabort.call(sig, ev); } catch (_) {}
    }
    for (let i = 0; i < listeners.length; i++) {
      try { listeners[i].fn.call(sig, ev); } catch (_) {}
    }
  }
  AbortSignal.abort = function(reason) {
    const sig = createAbortSignal();
    sig._aborted = true;
    sig._reason = defaultAbortReason(reason);
    return sig;
  };
  AbortSignal.timeout = function(ms) {
    const n = Number(ms);
    if (!Number.isFinite(n) || n < 0) {
      throw new TypeError('AbortSignal.timeout: timeout must be a non-negative finite number');
    }
    const sig = createAbortSignal();
    globalThis.setTimeout(function() {
      fireAbort(sig, makeNamedError('TimeoutError', 'The operation timed out.'));
    }, Math.floor(n));
    return sig;
  };
  function AbortController() {
    if (!(this instanceof AbortController)) {
      throw new TypeError("Constructor AbortController requires 'new'");
    }
    this.signal = createAbortSignal();
  }
  AbortController.prototype.abort = function(reason) {
    fireAbort(this.signal, reason);
  };
  globalThis.AbortSignal = AbortSignal;
  globalThis.AbortController = AbortController;

  function makeFetchHeaders(raw) {
    const map = Object.create(null);
    if (raw && typeof raw === 'object') {
      const keys = Object.keys(raw);
      for (let i = 0; i < keys.length; i++) {
        const k = keys[i];
        const lower = String(k).trim().toLowerCase();
        if (!lower || lower === 'set-cookie' || lower === 'set-cookie2') continue;
        map[lower] = String(raw[k]);
      }
    }
    return Object.freeze({
      get: function(name) {
        const k = String(name == null ? '' : name).trim().toLowerCase();
        return Object.prototype.hasOwnProperty.call(map, k) ? map[k] : null;
      },
      has: function(name) {
        const k = String(name == null ? '' : name).trim().toLowerCase();
        return Object.prototype.hasOwnProperty.call(map, k);
      },
      forEach: function(cb) {
        if (typeof cb !== 'function') return;
        const keys = Object.keys(map);
        for (let i = 0; i < keys.length; i++) cb(map[keys[i]], keys[i]);
      },
      entries: function() {
        return Object.keys(map).map(function(k) { return [k, map[k]]; });
      }
    });
  }

  function makeFetchError(message) {
    const msg = String(message || 'Network error');
    const err = new Error(msg);
    if (msg.indexOf('SecurityError:') === 0) err.name = 'SecurityError';
    else if (msg.indexOf('AbortError:') === 0) err.name = 'AbortError';
    else if (msg.indexOf('TimeoutError:') === 0) err.name = 'TimeoutError';
    return err;
  }

  let _fetchSeq = 0;
  globalThis.fetch = function(url, options) {
    let opts;
    let signal;
    let wireOpts;
    let wantsBlobResponse = false;
    try {
      opts = (options && typeof options === 'object') ? options : {};
      signal = opts.signal;
      if (signal && signal.aborted) {
        return Promise.reject(defaultAbortReason(signal.reason));
      }
      wireOpts = {};
      if (opts.method !== undefined) wireOpts.method = opts.method;
      if (opts.headers !== undefined) wireOpts.headers = opts.headers;
      if (opts.body !== undefined) wireOpts.body = opts.body;
      if (opts.timeoutMs !== undefined) wireOpts.timeoutMs = opts.timeoutMs;
      if (opts.maxBytes !== undefined) wireOpts.maxBytes = opts.maxBytes;
      if (opts.cache !== undefined) wireOpts.cache = opts.cache;
      if (opts.secretHeaders !== undefined) wireOpts.secretHeaders = opts.secretHeaders;
      if (opts.responseType !== undefined) wireOpts.responseType = opts.responseType;
      if (opts.bodyBlobId !== undefined) wireOpts.bodyBlobId = opts.bodyBlobId;
      if (opts.bodyMultipart !== undefined) wireOpts.bodyMultipart = opts.bodyMultipart;
      if (opts.bodyBlobSubstitutions !== undefined) wireOpts.bodyBlobSubstitutions = opts.bodyBlobSubstitutions;
      wantsBlobResponse = wireOpts.responseType !== undefined && wireOpts.responseType !== null &&
        String(wireOpts.responseType).trim().toLowerCase() === 'blob';
    } catch (err) {
      return Promise.reject(err);
    }
    return new Promise(function(resolve, reject) {
      const id = 'fetch_' + (++_fetchSeq) + '_' + Math.random().toString(36).substring(2, 9);
      wireOpts.requestId = id;
      let settled = false;
      let onAbort = null;
      function cleanup() {
        if (signal && onAbort && typeof signal.removeEventListener === 'function') {
          try { signal.removeEventListener('abort', onAbort); } catch (_) {}
        }
        onAbort = null;
        delete globalThis._aether_callbacks[id];
      }
      if (signal && typeof signal.addEventListener === 'function') {
        onAbort = function() {
          if (settled) return;
          settled = true;
          cleanup();
          try {
            globalThis._aether_plugin_queue.push({
              plugin: 'http',
              method: 'abort',
              callbackId: '',
              params: { requestId: id }
            });
          } catch (_) {}
          reject(defaultAbortReason(signal.reason));
        };
        signal.addEventListener('abort', onAbort, { once: true });
      }
      globalThis._aether_callbacks[id] = function(success, result) {
        if (settled) return;
        settled = true;
        cleanup();
        if (success) {
          if (wantsBlobResponse) {
            let handle = null;
            try {
              handle = result.body ? JSON.parse(result.body) : null;
            } catch (err) {
              reject(err);
              return;
            }
            resolve({
              ok: result.status >= 200 && result.status < 300,
              status: result.status,
              headers: makeFetchHeaders(result.headers),
              blob: handle
            });
            return;
          }
          resolve({
            ok: result.status >= 200 && result.status < 300,
            status: result.status,
            headers: makeFetchHeaders(result.headers),
            json: function() { return Promise.resolve(__aether_parse_json_view__(result.body)); },
            text: function() { return Promise.resolve(result.body); }
          });
        } else {
          reject(makeFetchError(result && result.error ? result.error : 'Network error'));
        }
      };
      try {
        globalThis._aether_plugin_queue.push({
          plugin: 'http',
          method: 'fetch',
          callbackId: id,
          params: { url: url, options: wireOpts }
        });
      } catch (err) {
        if (!settled) {
          settled = true;
          cleanup();
          reject(err);
        }
      }
    });
  };
})();

globalThis.input = new Proxy({}, {
  get(target, prop) {
    if (typeof prop === 'symbol') return undefined;
    return __aether_read_value__(String(prop));
  },
  set(target, prop, val) {
    if (typeof prop === 'symbol') return false;
    __aether_write_value__(String(prop), val);
    return true;
  }
});

// Canvas 2D immediate-mode host context (`ctx`) and per-canvas state caches.
// Everything canvas-related is private to this closure; the only globals are
// the frozen `ctx`, the invoke entry point, and the draw-fn registration hook.
(function() {
  // The host op, captured once: a closure variable is much cheaper in Boa than
  // a global lookup per call, and a draw fn can't swap it out.
  var OP = __aether_canvas_op__;
  // Mirrors `SECURITY_CANVAS_MAX_SAVE_DEPTH` (asserted in Rust next to this
  // bootstrap) so the property mirror stack drops the same saves the
  // encoder drops.
  var MAX_SAVE_DEPTH = 64;
  var hasOwn = Object.prototype.hasOwnProperty;
  // Per-canvas `Float64Array` scratch and frame counters, keyed by canvas id.
  var scratchById = Object.create(null);
  var frameCountById = Object.create(null);
  // Closed draw-fn registry (see `__aether_register_canvas_draw__`).
  var drawRegistry = Object.create(null);

  var DEFAULTS = {
    fillStyle: '#000000', strokeStyle: '#000000', lineWidth: 1, lineCap: 'butt',
    lineJoin: 'miter', miterLimit: 10, lineDashOffset: 0, globalAlpha: 1,
    globalCompositeOperation: 'source-over', font: '10px sans-serif',
    textAlign: 'start', textBaseline: 'alphabetic', shadowColor: 'rgba(0, 0, 0, 0)',
    shadowBlur: 0, shadowOffsetX: 0, shadowOffsetY: 0
  };
  var props = {};
  var lineDash = [];
  var stack = [];
  var droppedSaves = 0;
  // Current point and subpath start (`hasCur` is false when there is no
  // subpath), kept for `arcTo` / `ellipse`, which the display list has no
  // opcode for. Plain numbers rather than `[x, y]` arrays: path calls are the
  // hottest thing a draw fn does, and Boa allocates every array literal.
  var hasCur = false;
  var curX = 0, curY = 0, startX = 0, startY = 0;
  var _width = 300;
  var _height = 150;

  function resetProps() {
    for (var k in DEFAULTS) props[k] = DEFAULTS[k];
    lineDash = [];
    stack = [];
    droppedSaves = 0;
    hasCur = false;
  }
  resetProps();

  globalThis.__aether_canvas_reset_js_state__ = function(w, h) {
    resetProps();
    _width = +w || 300;
    _height = +h || 150;
  };

  // Finiteness without `arguments` or a call per value: `v - v` is 0 for a
  // finite number and NaN for NaN / ±Infinity. Callers coerce with unary `+`
  // first, which (unlike `Number()`) also rejects BigInt, as WebIDL does.
  function fin2(a, b) { return a - a === 0 && b - b === 0; }
  function fin4(a, b, c, d) { return a - a === 0 && b - b === 0 && c - c === 0 && d - d === 0; }
  function fin() {
    for (var i = 0; i < arguments.length; i++) {
      if (!isFinite(arguments[i])) return false;
    }
    return true;
  }
  function moveTo(x, y) {
    OP(31, x, y);
    curX = startX = x;
    curY = startY = y;
    hasCur = true;
  }
  function lineTo(x, y) {
    if (!hasCur) { moveTo(x, y); return; }
    OP(32, x, y);
    curX = x;
    curY = y;
  }
  // Appends an elliptical arc as cubic Béziers (<= 90° each), so it does not
  // depend on native arc conventions. Starts with a line from the current
  // point, as `arc` / `ellipse` do.
  function arcCubics(cx, cy, rx, ry, rot, a0, sweep) {
    var cr = Math.cos(rot), sr = Math.sin(rot);
    function pt(a) {
      var u = rx * Math.cos(a), v = ry * Math.sin(a);
      return [cx + u * cr - v * sr, cy + u * sr + v * cr];
    }
    function tan(a, k) {
      var u = -rx * Math.sin(a) * k, v = ry * Math.cos(a) * k;
      return [u * cr - v * sr, u * sr + v * cr];
    }
    var p0 = pt(a0);
    if (!hasCur) moveTo(p0[0], p0[1]); else lineTo(p0[0], p0[1]);
    var n = Math.max(1, Math.ceil(Math.abs(sweep) / (Math.PI / 2) - 1e-9));
    var step = sweep / n;
    var k = 4 / 3 * Math.tan(step / 4);
    for (var i = 0; i < n; i++) {
      var s = a0 + step * i, e = s + step;
      var ps = pt(s), pe = pt(e), ts = tan(s, k), te = tan(e, k);
      OP(34, ps[0] + ts[0], ps[1] + ts[1], pe[0] - te[0], pe[1] - te[1], pe[0], pe[1]);
      curX = pe[0];
      curY = pe[1];
    }
  }
  // Canvas `arc`/`ellipse` sweep normalization.
  function arcSweep(a0, a1, ccw) {
    var TAU = Math.PI * 2;
    var d = a1 - a0;
    if (!ccw) {
      if (d >= TAU) return TAU;
      d = d % TAU;
      return d < 0 ? d + TAU : d;
    }
    if (-d >= TAU) return -TAU;
    d = d % TAU;
    return d > 0 ? d - TAU : d;
  }
  function unsupported(name) {
    return function() {
      throw new TypeError('ctx.' + name + ' is not supported in Aether <canvas>');
    };
  }

  function makeGradient(gradId) {
    var g = {
      __aether_grad_id__: gradId,
      addColorStop: function(offset, color) {
        OP(14, gradId, +offset, String(color));
        return g;
      }
    };
    return Object.freeze(g);
  }

  var ctx = {
    save: function() {
      OP(1);
      if (stack.length >= MAX_SAVE_DEPTH) { droppedSaves++; return; }
      var snap = {};
      for (var k in DEFAULTS) snap[k] = props[k];
      snap.lineDash = lineDash.slice();
      stack.push(snap);
    },
    restore: function() {
      OP(2);
      if (droppedSaves > 0) { droppedSaves--; return; }
      var snap = stack.pop();
      if (!snap) return;
      for (var k in DEFAULTS) props[k] = snap[k];
      lineDash = snap.lineDash;
    },
    transform: function(a, b, c, d, e, f) {
      OP(3, +a, +b, +c, +d, +e, +f);
    },
    setTransform: function(a, b, c, d, e, f) {
      if (a !== null && typeof a === 'object') {
        var m = a;
        a = m.a !== undefined ? m.a : 1; b = m.b || 0; c = m.c || 0;
        d = m.d !== undefined ? m.d : 1; e = m.e || 0; f = m.f || 0;
      } else if (arguments.length === 0) {
        a = 1; b = 0; c = 0; d = 1; e = 0; f = 0;
      }
      OP(9, +a, +b, +c, +d, +e, +f);
    },
    resetTransform: function() { OP(26); },
    translate: function(tx, ty) { OP(4, +tx, +ty); },
    rotate: function(angle) { OP(5, +angle); },
    scale: function(sx, sy) { OP(6, +sx, sy !== undefined ? +sy : +sx); },
    beginPath: function() { OP(30); hasCur = false; },
    // The path methods are inlined (no helper call) because they dominate
    // draw time; keep them in step with `moveTo` / `lineTo` above.
    moveTo: function(x, y) {
      x = +x; y = +y;
      if (x - x !== 0 || y - y !== 0) return;
      OP(31, x, y);
      curX = startX = x;
      curY = startY = y;
      hasCur = true;
    },
    lineTo: function(x, y) {
      x = +x; y = +y;
      if (x - x !== 0 || y - y !== 0) return;
      if (hasCur) {
        OP(32, x, y);
        curX = x;
        curY = y;
      } else {
        OP(31, x, y);
        curX = startX = x;
        curY = startY = y;
        hasCur = true;
      }
    },
    quadraticCurveTo: function(cpx, cpy, x, y) {
      cpx = +cpx; cpy = +cpy; x = +x; y = +y;
      if (!fin4(cpx, cpy, x, y)) return;
      if (!hasCur) moveTo(cpx, cpy);
      OP(33, cpx, cpy, x, y);
      curX = x;
      curY = y;
    },
    bezierCurveTo: function(cp1x, cp1y, cp2x, cp2y, x, y) {
      cp1x = +cp1x; cp1y = +cp1y; cp2x = +cp2x; cp2y = +cp2y; x = +x; y = +y;
      if (!fin4(cp1x, cp1y, cp2x, cp2y) || !fin2(x, y)) return;
      if (!hasCur) moveTo(cp1x, cp1y);
      OP(34, cp1x, cp1y, cp2x, cp2y, x, y);
      curX = x;
      curY = y;
    },
    arc: function(x, y, r, startAngle, endAngle, ccw) {
      x = +x; y = +y; r = +r;
      startAngle = +startAngle; endAngle = +endAngle;
      if (!fin(x, y, r, startAngle, endAngle)) return;
      if (r < 0) throw new RangeError('IndexSizeError: negative radius');
      arcCubics(x, y, r, r, 0, startAngle, arcSweep(startAngle, endAngle, Boolean(ccw)));
    },
    ellipse: function(x, y, rx, ry, rot, startAngle, endAngle, ccw) {
      x = +x; y = +y; rx = +rx; ry = +ry;
      rot = +rot; startAngle = +startAngle; endAngle = +endAngle;
      if (!fin(x, y, rx, ry, rot, startAngle, endAngle)) return;
      if (rx < 0 || ry < 0) throw new RangeError('IndexSizeError: negative radius');
      arcCubics(x, y, rx, ry, rot, startAngle, arcSweep(startAngle, endAngle, Boolean(ccw)));
    },
    arcTo: function(x1, y1, x2, y2, r) {
      x1 = +x1; y1 = +y1; x2 = +x2; y2 = +y2; r = +r;
      if (!fin(x1, y1, x2, y2, r)) return;
      if (r < 0) throw new RangeError('IndexSizeError: negative radius');
      if (!hasCur) moveTo(x1, y1);
      var x0 = curX, y0 = curY;
      var ax = x0 - x1, ay = y0 - y1, bx = x2 - x1, by = y2 - y1;
      var la = Math.sqrt(ax * ax + ay * ay), lb = Math.sqrt(bx * bx + by * by);
      var cross = ax * by - ay * bx;
      if (r === 0 || la === 0 || lb === 0 || Math.abs(cross) < 1e-9 * la * lb) {
        lineTo(x1, y1);
        return;
      }
      ax /= la; ay /= la; bx /= lb; by /= lb;
      var cosT = Math.max(-1, Math.min(1, ax * bx + ay * by));
      var half = Math.acos(cosT) / 2;
      var dist = r / Math.tan(half);
      var t1x = x1 + ax * dist, t1y = y1 + ay * dist;
      var t2x = x1 + bx * dist, t2y = y1 + by * dist;
      var mx = ax + bx, my = ay + by, ml = Math.sqrt(mx * mx + my * my);
      var cd = r / Math.sin(half);
      var cx = x1 + mx / ml * cd, cy = y1 + my / ml * cd;
      var a0 = Math.atan2(t1y - cy, t1x - cx), a1 = Math.atan2(t2y - cy, t2x - cx);
      // The fillet always takes the short way round (< 180°).
      var sweep = a1 - a0;
      while (sweep > Math.PI) sweep -= Math.PI * 2;
      while (sweep < -Math.PI) sweep += Math.PI * 2;
      arcCubics(cx, cy, r, r, 0, a0, sweep);
    },
    rect: function(x, y, w, h) {
      x = +x; y = +y; w = +w; h = +h;
      if (!fin4(x, y, w, h)) return;
      moveTo(x, y);
      OP(32, x + w, y);
      OP(32, x + w, y + h);
      OP(32, x, y + h);
      OP(36);
    },
    roundRect: function(x, y, w, h, radii) {
      x = +x; y = +y; w = +w; h = +h;
      var r = Array.isArray(radii) ? radii[0] : radii;
      if (r !== null && typeof r === 'object') r = r.x;
      r = +(r || 0);
      if (!fin(x, y, w, h, r)) return;
      if (r < 0) throw new RangeError('IndexSizeError: negative radius');
      r = Math.min(r, Math.abs(w) / 2, Math.abs(h) / 2);
      if (r === 0) { ctx.rect(x, y, w, h); return; }
      var sx = w < 0 ? -1 : 1, sy = h < 0 ? -1 : 1;
      var rx = r * sx, ry = r * sy;
      moveTo(x + rx, y);
      lineTo(x + w - rx, y);
      ctx.arcTo(x + w, y, x + w, y + ry, r);
      lineTo(x + w, y + h - ry);
      ctx.arcTo(x + w, y + h, x + w - rx, y + h, r);
      lineTo(x + rx, y + h);
      ctx.arcTo(x, y + h, x, y + h - ry, r);
      lineTo(x, y + ry);
      ctx.arcTo(x, y, x + rx, y, r);
      OP(36);
      curX = startX = x;
      curY = startY = y;
    },
    closePath: function() {
      OP(36);
      if (hasCur) {
        curX = startX;
        curY = startY;
      }
    },
    fill: function(fillRule) { OP(37, typeof fillRule === 'string' ? fillRule : 'nonzero'); },
    stroke: function() { OP(38); },
    clip: function(fillRule) { OP(39, typeof fillRule === 'string' ? fillRule : 'nonzero'); },
    clearRect: function(x, y, w, h) { OP(40, +x, +y, +w, +h); },
    fillRect: function(x, y, w, h) { OP(41, +x, +y, +w, +h); },
    strokeRect: function(x, y, w, h) { OP(42, +x, +y, +w, +h); },
    fillRoundRect: function(x, y, w, h, rx, ry) {
      OP(43, +x, +y, +w, +h, +(rx || 0), +(ry !== undefined ? ry : (rx || 0)));
    },
    fillText: function(text, x, y) { OP(44, String(text), +x, +y); },
    // There is no stroked-text opcode; outlines are drawn filled.
    strokeText: function(text, x, y) { OP(44, String(text), +x, +y); },
    measureText: function(text) { return __aether_canvas_measure_text__(String(text)); },
    setLineDash: function(segments) {
      if (!Array.isArray(segments)) return;
      var copy = [];
      for (var i = 0; i < segments.length; i++) {
        var n = +segments[i];
        if (!isFinite(n) || n < 0) return;
        copy.push(n);
      }
      if (copy.length % 2 === 1) copy = copy.concat(copy);
      lineDash = copy;
      OP(20, copy);
    },
    getLineDash: function() { return lineDash.slice(); },
    createLinearGradient: function(x0, y0, x1, y1) {
      return makeGradient(OP(12, +x0, +y0, +x1, +y1));
    },
    createRadialGradient: function(x0, y0, r0, x1, y1, r1) {
      return makeGradient(OP(13, +x0, +y0, +r0, +x1, +y1, +r1));
    },
    drawPath: function(d) {
      OP(48, String(d));
      // The path data's end point isn't tracked here.
      hasCur = false;
    },
    // Intentionally absent (readback / fingerprinting / cross-origin surfaces).
    getImageData: unsupported('getImageData'),
    putImageData: unsupported('putImageData'),
    createImageData: unsupported('createImageData'),
    drawImage: unsupported('drawImage'),
    createPattern: unsupported('createPattern'),
    isPointInPath: function(x, y, fillRule) {
      return OP(49, +x, +y, typeof fillRule === 'string' ? fillRule : 'nonzero');
    },
    isPointInStroke: unsupported('isPointInStroke'),
    toDataURL: unsupported('toDataURL'),
    toBlob: unsupported('toBlob')
  };

  // Property mirrors. Invalid values are ignored, as the canvas spec requires.
  function numProp(name, op, valid) {
    return {
      get: function() { return props[name]; },
      set: function(v) {
        var n = +v;
        if (!isFinite(n) || (valid && !valid(n))) return;
        props[name] = n;
        OP(op, n);
      },
      enumerable: true
    };
  }
  function strProp(name, op) {
    return {
      get: function() { return props[name]; },
      set: function(v) { props[name] = String(v); OP(op, props[name]); },
      enumerable: true
    };
  }
  Object.defineProperties(ctx, {
    width: { get: function() { return _width; }, enumerable: true },
    height: { get: function() { return _height; }, enumerable: true },
    fillStyle: {
      get: function() { return props.fillStyle; },
      set: function(v) {
        if (v && typeof v === 'object' && typeof v.__aether_grad_id__ === 'number') {
          if (v.__aether_grad_id__ < 0) return;
          props.fillStyle = v;
          OP(15, v.__aether_grad_id__);
        } else {
          props.fillStyle = String(v);
          OP(10, props.fillStyle);
        }
      },
      enumerable: true
    },
    strokeStyle: strProp('strokeStyle', 11),
    lineWidth: numProp('lineWidth', 16, function(n) { return n > 0; }),
    lineCap: strProp('lineCap', 17),
    lineJoin: strProp('lineJoin', 18),
    miterLimit: numProp('miterLimit', 19, function(n) { return n > 0; }),
    lineDashOffset: numProp('lineDashOffset', 21),
    globalAlpha: numProp('globalAlpha', 7, function(n) { return n >= 0 && n <= 1; }),
    globalCompositeOperation: strProp('globalCompositeOperation', 8),
    font: strProp('font', 45),
    textAlign: strProp('textAlign', 46),
    textBaseline: strProp('textBaseline', 47),
    shadowBlur: numProp('shadowBlur', 22, function(n) { return n >= 0; }),
    shadowOffsetX: numProp('shadowOffsetX', 23),
    shadowOffsetY: numProp('shadowOffsetY', 24),
    shadowColor: strProp('shadowColor', 25)
  });

  globalThis.__aether_canvas_ctx__ = Object.freeze(ctx);

  // Draw functions register themselves here (first registration wins). The
  // map is closed over, so no other script can read or replace an entry.
  globalThis.__aether_register_canvas_draw__ = function(name, fn) {
    if (typeof name !== 'string' || typeof fn !== 'function') {
      throw new TypeError('__aether_register_canvas_draw__(name: string, fn: function)');
    }
    if (hasOwn.call(drawRegistry, name)) return false;
    drawRegistry[name] = fn;
    return true;
  };

  var HOST_NAMES = {
    eval: 1, Function: 1, getState: 1, setState: 1, fetch: 1,
    setTimeout: 1, clearTimeout: 1, setInterval: 1, clearInterval: 1
  };
  // Resolves a draw fn by name: the registry first, then (for compiled
  // modules that publish by name) a same-named function in `Aether.helpers`
  // or on the global object. Only plain identifiers qualify, and never host
  // entry points. Draw fn source text is never evaluated.
  function resolveDrawFn(name) {
    if (hasOwn.call(drawRegistry, name)) return drawRegistry[name];
    if (!/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name) || hasOwn.call(HOST_NAMES, name)) return undefined;
    if (name.indexOf('_aether_') === 0) return undefined;
    if (name.indexOf('__aether_') === 0
        && (name.indexOf('__aether_canvas_') !== 0 || /__$/.test(name))) {
      return undefined;
    }
    var helpers = globalThis.Aether && globalThis.Aether.helpers;
    var fn = helpers && hasOwn.call(helpers, name) ? helpers[name] : undefined;
    if (typeof fn !== 'function' && hasOwn.call(globalThis, name)) fn = globalThis[name];
    return typeof fn === 'function' ? fn : undefined;
  }

  // `frame.format`: the page's locale-aware formatters (the same functions
  // as the `formatNumber` / `formatDateTime` / `toFixed` globals), so a draw
  // function labels axes and readouts exactly as SSR and the web do.
  var formatBundle = null;
  function canvasFormat() {
    if (formatBundle === null) {
      // An untrusted realm may not carry every formatter; a missing one
      // falls back to String() rather than failing the frame.
      var A = globalThis.Aether || {};
      var pick = function(name) {
        if (typeof A[name] === 'function') return A[name];
        if (typeof globalThis[name] === 'function') return globalThis[name];
        return function(v) { return String(v); };
      };
      formatBundle = Object.freeze({
        number: pick('formatNumber'), dateTime: pick('formatDateTime'), toFixed: pick('toFixed')
      });
    }
    return formatBundle;
  }

  globalThis.__aether_invoke_canvas_draw__ = function(
    canvasId, drawFn, scratchFloats, t, dt, width, height, dpr, px, py, pdown, pvx, pvy
  ) {
    globalThis.__aether_canvas_reset_js_state__(width, height);
    var id = String(canvasId);
    var scratch = scratchById[id];
    if (!scratch || scratch.length !== scratchFloats) {
      scratch = new Float64Array(scratchFloats);
      scratchById[id] = scratch;
      frameCountById[id] = 0;
    }
    var frameCount = frameCountById[id]++;
    var fn = resolveDrawFn(String(drawFn));
    if (typeof fn !== 'function') {
      throw new Error('Canvas draw function not found: ' + drawFn);
    }
    var down = Boolean(pdown);
    var pointer = Object.freeze({
      x: px, y: py, isDown: down, velocityX: pvx, velocityY: pvy,
      down: down, vx: pvx, vy: pvy
    });
    // `frame` is frozen but `frame.scratch` stays writable: it is the one
    // piece of state that persists across frames.
    var frame = Object.freeze({
      t: t, dt: dt, frameCount: frameCount, width: width, height: height,
      dpr: dpr, pointer: pointer, scratch: scratch, format: canvasFormat()
    });
    var state = new Proxy({}, {
      get: function(target, prop) {
        if (typeof prop === 'symbol') return undefined;
        return globalThis.Aether.read(String(prop));
      },
      set: function() {
        throw new TypeError('State writes are forbidden inside a Canvas draw function');
      },
      defineProperty: function() {
        throw new TypeError('State writes are forbidden inside a Canvas draw function');
      },
      deleteProperty: function() {
        throw new TypeError('State writes are forbidden inside a Canvas draw function');
      }
    });
    // `(ctx, frame, state, props)`. A throw is returned as its description,
    // not rethrown: Boa 0.21 leaves the stack slots of every frame between
    // the thrower and the host behind when an error unwinds out of the
    // host's call, and those add up across frames until no script has stack
    // left. Returning normally from here releases them.
    try {
      fn(globalThis.__aether_canvas_ctx__, frame, state, EMPTY_PROPS);
    } catch (e) {
      return describeError(e);
    }
    return undefined;
  };
  function describeError(e) {
    try {
      var text = String(e);
      return text === '' ? 'Error' : text;
    } catch (ignored) {
      return 'Error';
    }
  }
  var EMPTY_PROPS = Object.freeze({});
})();
"#;

/// Locks the host surface after the bootstrap.
///
/// `Object.freeze` is shallow, so every object a script could otherwise
/// monkey-patch is frozen individually: the `Aether` namespace and each of
/// its sub-objects, `console`, the plugin queue and the callback resolver,
/// and the native `__aether_*__` entry points. The global *bindings* are also
/// made non-writable and non-configurable so `globalThis.Aether = {...}`
/// cannot swap the whole object out. Two things stay mutable by design:
/// `Aether.helpers`, which compiled screen modules publish onto, and
/// `_aether_callbacks`, which is the registry of pending host callbacks.
#[cfg(feature = "boa_scripting")]
pub(crate) const FREEZE_JS: &str = r#"
(function() {
  const g = globalThis;
  const lock = function(name) {
    Object.defineProperty(g, name, { writable: false, configurable: false });
  };
  const deepFreeze = function(obj) {
    if (obj === null || (typeof obj !== 'object' && typeof obj !== 'function')) return;
    if (Object.isFrozen(obj)) return;
    Object.freeze(obj);
    for (const key of Object.getOwnPropertyNames(obj)) {
      if (key === 'helpers' || key === 'state' || key === 'storage' || key === 'session') continue;
      const desc = Object.getOwnPropertyDescriptor(obj, key);
      if (desc && 'value' in desc) deepFreeze(desc.value);
    }
  };
  deepFreeze(g.Aether);
  deepFreeze(g.console);
  deepFreeze(g._aether_plugin_queue);
  deepFreeze(g.__aether_canvas_ctx__);
  Object.freeze(g._aether_resolve_callback);
  Object.freeze(g.__aether_canvas_reset_js_state__);
  Object.freeze(g.__aether_invoke_canvas_draw__);
  Object.freeze(g.__aether_register_canvas_draw__);
  Object.freeze(g.__aether_invoke_mcp_teardown__);
  Object.freeze(g.formatNumber);
  Object.freeze(g.formatDateTime);
  Object.freeze(g.formatRelativeTime);
  Object.freeze(g.formatList);
  Object.freeze(g.formatMessage);
  Object.freeze(g.toFixed);
  Object.freeze(g.useTranslation);
  Object.freeze(g.useAuth);
  Object.freeze(g.useNotifications);
  Object.freeze(g.setTimeout);
  Object.freeze(g.clearTimeout);
  Object.freeze(g.setInterval);
  Object.freeze(g.clearInterval);
  Object.freeze(g.fetch);
  Object.freeze(g.AbortController);
  Object.freeze(g.AbortController.prototype);
  Object.freeze(g.AbortSignal);
  Object.freeze(g.AbortSignal.prototype);
  const names = [
    'Aether', 'aether', 'console', 'input',
    'formatNumber', 'parseNumber', 'formatDateTime', 'formatRelativeTime', 'formatList',
    'formatMessage', 'toFixed', 'i18n', 'useTranslation', 'useAuth', 'useNotifications',
    '_aether_callbacks', '_aether_plugin_queue', '_aether_resolve_callback',
    '__aether_canvas_ctx__', '__aether_canvas_reset_js_state__',
    '__aether_invoke_canvas_draw__', '__aether_register_canvas_draw__',
    '__aether_invoke_mcp_teardown__',
    'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'fetch',
    'AbortController', 'AbortSignal',
    '__aether_read_value__', '__aether_write_value__',
    '__aether_get_entity__', '__aether_parse_json_view__',
    '__aether_enqueue_plugin__', '__aether_mcp_app_call__', '__aether_console_log__',
    '__aether_router_loc_context__', '__aether_take_host_event__',
    '__aether_canonical_json__',
    '__aether_format_number__', '__aether_parse_number__', '__aether_format_date_time__',
    '__aether_format_relative_time__', '__aether_format_list__',
    '__aether_format_message__', '__aether_message_exists__', '__aether_to_fixed__',
    '__aether_locale_direction__', '__aether_canonical_locale__',
    '__aether_canvas_op__', '__aether_canvas_measure_text__'
  ];
  for (const name of names) {
    if (Object.prototype.hasOwnProperty.call(g, name)) {
      Object.freeze(g[name] && typeof g[name] === 'function' ? g[name] : undefined);
      lock(name);
    }
  }
})();
"#;
