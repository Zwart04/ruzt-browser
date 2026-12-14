/* Ruzt Extension Runtime shim (injected on macOS/Linux builds).
 *
 * Provides a chrome.* subset backed by the Rust host over IPC:
 *   chrome.storage.local / .session  get/set/remove/clear
 *   chrome.tabs.query / get / create
 *   chrome.runtime.id, chrome.i18n.getUILanguage
 * Callbacks and MV3-style promises are both supported.
 * Unsupported (documented): background/service-worker execution,
 * webRequest, native messaging, alarms, cookies, declarativeNetRequest.
 */
function extensionApi(key, id) {
  const send = window.ipc.postMessage.bind(window.ipc);
  const stringify = JSON.stringify;
  const runtime = {id, lastError: null};
  const pending = new Map();
  const previous = window.__ruzt_ext_reply;
  window.__ruzt_ext_reply = function (reqid, payloadJson, error) {
    const entry = pending.get(reqid);
    if (!entry) return previous?.(reqid, payloadJson, error);
    pending.delete(reqid);
    if (error) entry.reject(new Error(error));
    else entry.resolve(JSON.parse(payloadJson));
  };

  function callExt(message) {
    const reqid = crypto.getRandomValues(new Uint32Array(4)).join('-');
    return new Promise((resolve, reject) => {
      pending.set(reqid, {resolve, reject});
      try { send(key + ':' + stringify({...message, reqid})); }
      catch (error) { pending.delete(reqid); reject(error); }
    });
  }

  function withCallback(promise, callback) {
    if (callback) promise.then(callback, function (error) {
      runtime.lastError = {message:error.message};
      try { callback(); } finally { runtime.lastError = null; }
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
        var p = callExt({ kind: "storage", area: areaName, op: "get", keys: n.ipcKeys })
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
        var p = callExt({ kind: "storage", area: areaName, op: "set", values: values || {} });
        return withCallback(p, callback);
      },
      remove: function (keys, callback) {
        var p = callExt({ kind: "storage", area: areaName, op: "remove", keys: keys });
        return withCallback(p, callback);
      },
      clear: function (callback) {
        var p = callExt({ kind: "storage", area: areaName, op: "clear" });
        return withCallback(p, callback);
      }
    };
  }

  function tabsQuery(queryInfo, callback) {
    if (typeof queryInfo === "function") { callback = queryInfo; queryInfo = {}; }
    var p = callExt({ kind: "tabs.query", query: queryInfo || {} });
    return withCallback(p, callback);
  }

  return {
    runtime,
    storage: {local: storageArea('local'), session: storageArea('session')},
    tabs: {
      query: tabsQuery,
      get: (tabId, callback) => withCallback(tabsQuery({}).then(all => all.find(t => t.id === tabId)), callback),
      create: (props, callback) => withCallback(callExt({kind:'tabs.create', url:props?.url || 'about:blank'}), callback)
    },
    i18n: {getUILanguage: () => navigator.language || 'en'}
  };
}
