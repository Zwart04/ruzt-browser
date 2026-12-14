/* Ruzt Extension Runtime shim (injected on macOS/Linux builds).
 *
 * Provides a chrome.* subset backed by the Rust host over IPC:
 *   chrome.storage.local / .session  get/set/remove/clear
 *   chrome.tabs.query / get / create
 *   chrome.runtime.getURL / id, chrome.i18n.getMessage (identity)
 * Callbacks and MV3-style promises are both supported.
 * Unsupported (documented): background/service-worker execution,
 * webRequest, native messaging, alarms, cookies, declarativeNetRequest.
 * This file deliberately contains no template placeholders other than the
 * surrounding Rust code setting window.__ruzt_tabid before injection.
 */
(function () {
  if (window.__ruzt_shim_loaded) return;
  window.__ruzt_shim_loaded = true;

  var callbacks = {};
  var seq = 0;

  window.__ruzt_ext_reply = function (reqid, payloadJson, error) {
    var entry = callbacks[reqid];
    if (!entry) return;
    delete callbacks[reqid];
    if (error) {
      entry.reject(new Error(error));
      return;
    }
    var value = null;
    try { value = JSON.parse(payloadJson); } catch (e) { value = null; }
    if (entry.callback) {
      try { entry.callback(value); } catch (e) {}
    }
    if (entry.resolve) entry.resolve(value);
  };

  function callExt(message, callback) {
    var reqid = "r" + (++seq);
    var promise = new Promise(function (resolve, reject) {
      callbacks[reqid] = { resolve: resolve, reject: reject, callback: callback || null };
    });
    message.reqid = reqid;
    message.tabid = window.__ruzt_tabid || 0;
    try {
      window.ipc.postMessage("ext:" + JSON.stringify(message));
    } catch (e) {
      window.__ruzt_ext_reply(reqid, null, 'Extension bridge unavailable');
    }
    return promise;
  }

  function withCallback(promise, callback) {
    if (callback) promise.then(callback, function (error) {
      window.chrome.runtime.lastError = {message:error.message};
      try { callback(); } finally { window.chrome.runtime.lastError = null; }
    });
    return promise;
  }

  function storageArea(areaName) {
    function normalizeKeys(keys) {
      if (keys === undefined || keys === null) return { ipcKeys: null, defaults: null };
      if (typeof keys === "string") return { ipcKeys: keys, defaults: null };
      if (Array.isArray(keys)) return { ipcKeys: keys, defaults: null };
      if (typeof keys === "object") return { ipcKeys: Object.keys(keys), defaults: keys };
      return { ipcKeys: null, defaults: null };
    }
    return {
      get: function (keys, callback) {
        if (typeof keys === "function") { callback = keys; keys = null; }
        var n = normalizeKeys(keys);
        var p = callExt({ kind: "storage", extid: "ruzt-global", area: areaName, op: "get", keys: n.ipcKeys }, null)
          .then(function (result) {
            var out = result || {};
            if (n.defaults) {
              Object.keys(n.defaults).forEach(function (k) {
                if (!(k in out)) out[k] = n.defaults[k];
              });
            }
            return out;
          });
        return withCallback(p, callback);
      },
      set: function (values, callback) {
        var p = callExt({ kind: "storage", extid: "ruzt-global", area: areaName, op: "set", values: values || {} }, null);
        return withCallback(p, callback);
      },
      remove: function (keys, callback) {
        var p = callExt({ kind: "storage", extid: "ruzt-global", area: areaName, op: "remove", keys: keys }, null);
        return withCallback(p, callback);
      },
      clear: function (callback) {
        var p = callExt({ kind: "storage", extid: "ruzt-global", area: areaName, op: "clear" }, null);
        return withCallback(p, callback);
      }
    };
  }

  function tabsQuery(queryInfo, callback) {
    if (typeof queryInfo === "function") { callback = queryInfo; queryInfo = {}; }
    var p = callExt({ kind: "tabs.query", query: queryInfo || {} }, null);
    return withCallback(p, callback);
  }

  if (!window.chrome) {
    window.chrome = {
      runtime: {
        id: "ruzt-runtime",
        lastError: null,
        getURL: function (path) {
          return "chrome-extension://ruzt-runtime/" + String(path || "").replace(/^\//, "");
        },
        onMessage: { addListener: function () {}, removeListener: function () {} },
        onInstalled: { addListener: function () {} },
        sendMessage: function (message, callback) {
          var p = callExt({ kind: "runtime.sendMessage", message: message }, null);
          return withCallback(p, callback);
        }
      },
      storage: {
        local: storageArea("local"),
        session: storageArea("session"),
        onChanged: { addListener: function () {}, removeListener: function () {} }
      },
      tabs: {
        query: tabsQuery,
        get: function (tabId, callback) {
          var p = callExt({ kind: "tabs.query", query: {} }, null).then(function (all) {
            var found = null;
            (all || []).forEach(function (t) { if (t.id === tabId) found = t; });
            return found;
          });
          return withCallback(p, callback);
        },
        create: function (props, callback) {
          props = props || {};
          var p = callExt({ kind: "tabs.create", url: props.url || "about:blank" }, null);
          return withCallback(p, callback);
        },
        onUpdated: { addListener: function () {}, removeListener: function () {} },
        onActivated: { addListener: function () {}, removeListener: function () {} },
        onCreated: { addListener: function () {}, removeListener: function () {} },
        onRemoved: { addListener: function () {}, removeListener: function () {} }
      },
      i18n: {
        getMessage: function (name) { return name; },
        getUILanguage: function () { return navigator.language || "en"; }
      }
    };
  }
})();
