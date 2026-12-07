(function (config) {
    // SPDX-FileCopyrightText: The Tarn contributors
    // SPDX-License-Identifier: GPL-3.0-or-later
    'use strict';
    const post = globalThis.__tarnExtPost;
    try { delete globalThis.__tarnExtPost; } catch (e) {}
    if (typeof post !== 'function' || Object.prototype.hasOwnProperty.call(globalThis, '__tarnExtReceive')) return;
    const pending = new Map();
    const listeners = { message: new Set(), changed: new Set(), clicked: new Set(), installed: new Set(), startup: new Set(), connect: new Set() };
    const ports = new Map();
    const tabEvents = new Map(['onCreated', 'onUpdated', 'onActivated', 'onRemoved'].map(name => ['tabs.' + name, new Set()]));
    const alarmEvents = new Map([['alarms.onAlarm', new Set()]]);
    const navEvents = ['onBeforeNavigate', 'onCommitted', 'onDOMContentLoaded', 'onCompleted', 'onErrorOccurred', 'onHistoryStateUpdated', 'onReferenceFragmentUpdated', 'onCreatedNavigationTarget', 'onTabReplaced'];
    const pageEvents = new Map(['contextMenus.onClicked', 'commands.onCommand', 'notifications.onClicked', 'notifications.onClosed', 'notifications.onButtonClicked', 'downloads.onChanged', 'downloads.onCreated', 'downloads.onErased', 'permissions.onAdded', 'permissions.onRemoved', ...navEvents.map(name => 'webNavigation.' + name)].map(name => [name, new Set()]));
    const menuClicks = new Map();
    const areaChanged = new Map(['local', 'sync', 'session', 'managed'].map(area => [area, new Set()]));
    const NO_RECEIVER = 'Could not establish connection. Receiving end does not exist.';
    const source = Function.prototype.call.bind(Function.prototype.toString);
    let next = 1, lastError;

    const send = (call, args) => new Promise((resolve, reject) => {
        const id = next++;
        pending.set(id, { resolve, reject });
        try {
            post(JSON.stringify({ id, call, args }));
        } catch (e) {
            pending.delete(id);
            reject(new Error('The message could not be sent.'));
        }
    });

    const answer = (promise, callback) => {
        if (!callback) return promise;
        promise.then(value => callback(value), error => {
            lastError = { message: String((error && error.message) || error) };
            try { callback(); } finally { lastError = undefined; }
        });
    };

    const api = call => (...args) => {
        const callback = typeof args[args.length - 1] === 'function' ? args.pop() : null;
        return answer(send(call, args), callback);
    };

    const event = set => ({
        addListener: f => { if (typeof f === 'function') set.add(f); },
        removeListener: f => { set.delete(f); },
        hasListener: f => set.has(f),
    });

    const deliver = m => {
        let answered = false, kept = false;
        const respond = response => {
            if (answered) return;
            answered = true;
            post(JSON.stringify({ id: null, call: 'reply', args: [m.delivery, response === undefined ? null : response] }));
        };
        for (const f of [...listeners.message]) {
            let out;
            try { out = f(m.message, m.sender, respond); } catch (e) { continue; }
            if (out === true) kept = true;
            else if (out && typeof out.then === 'function') {
                kept = true;
                out.then(respond, () => respond(undefined));
            }
        }
        if (!kept) respond(undefined);
    };

    const fire = (set, ...args) => {
        for (const f of [...set]) {
            try { f(...args); } catch (e) {}
        }
    };

    const notify = (type, ...args) => post(JSON.stringify({ id: null, call: type, args }));

    const makePort = (reference, name, sender) => {
        const message = new Set(), disconnect = new Set();
        const port = {
            name,
            sender,
            postMessage: m => {
                if (!ports.has(reference)) throw new Error('Attempting to use a disconnected port object');
                try { notify('port.post', reference, m); } catch (e) {}
            },
            disconnect: () => { if (ports.delete(reference)) notify('port.disconnect', reference); },
            onMessage: event(message),
            onDisconnect: event(disconnect),
        };
        ports.set(reference, { port, message, disconnect });
        return port;
    };

    const closed = (open, error) => {
        lastError = typeof error === 'string' ? { message: error } : undefined;
        try { fire(open.disconnect, open.port); } finally { lastError = undefined; }
    };

    const refuse = reference => {
        const open = ports.get(reference);
        ports.delete(reference);
        Promise.resolve().then(() => closed(open, NO_RECEIVER));
    };

    const openPort = (kind, name, ...target) => {
        const reference = -(next++);
        const port = makePort(reference, String(name || ''), undefined);
        try {
            if (kind === null) throw new Error(NO_RECEIVER);
            notify('port.open', reference, kind, port.name, ...target);
        } catch (e) { refuse(reference); }
        return port;
    };

    const receive = json => {
        let m;
        try { m = JSON.parse(json); } catch (e) { return; }
        if (!m || typeof m !== 'object') return;
        if (m.event === 'runtime.onMessage') return deliver(m);
        if (m.event === 'storage.onChanged') {
            fire(listeners.changed, m.changes, m.area);
            return fire(areaChanged.get(m.area) || new Set(), m.changes);
        }
        if (m.event === 'action.onClicked') return fire(listeners.clicked, m.tab);
        if (m.event === 'runtime.onInstalled') return fire(listeners.installed, m.details);
        if (m.event === 'runtime.onStartup') return fire(listeners.startup);
        const eventSet = tabEvents.get(m.event) || alarmEvents.get(m.event) || pageEvents.get(m.event);
        if (eventSet) {
            const args = Array.isArray(m.args) ? m.args : [];
            const click = m.event === 'contextMenus.onClicked' && args[0] && menuClicks.get(String(args[0].menuItemId));
            if (click) fire(new Set([click]), ...args);
            return fire(eventSet, ...args);
        }
        if (m.event === 'runtime.onConnect') {
            if (!listeners.connect.size) return notify('port.disconnect', m.port, true);
            return fire(listeners.connect, makePort(m.port, String(m.name || ''), m.sender));
        }
        const open = ports.get(m.port);
        if (m.event === 'port.onMessage') return open && fire(open.message, m.message, open.port);
        if (m.event === 'port.onDisconnect') {
            if (!open) return;
            ports.delete(m.port);
            return closed(open, m.error);
        }
        const p = pending.get(m.id);
        if (!p) return;
        pending.delete(m.id);
        if (typeof m.error === 'string') p.reject(new Error(m.error));
        else p.resolve(m.result === null ? undefined : m.result);
    };
    Object.defineProperty(globalThis, '__tarnExtReceive', { value: receive });

    const getMessage = (name, substitutions) => {
        const text = config.messages[String(name).toLowerCase()];
        if (typeof text !== 'string') return '';
        const list = substitutions == null ? [] : Array.isArray(substitutions) ? substitutions.map(String) : [String(substitutions)];
        return text.replace(/\$(\$|[1-9])/g, (_, n) => n === '$' ? '$' : (list[n - 1] ?? ''));
    };

    const sendToPages = api('runtime.sendMessage');
    const runtime = {
        id: config.id,
        getURL: path => config.base + String(path).replace(/^\/+/, ''),
        getManifest: () => JSON.parse(config.manifest),
        sendMessage: (...args) => {
            if (typeof args[0] !== 'string' || args.length < 2 || typeof args[1] === 'function') return sendToPages(...args);
            const [id, ...rest] = args;
            if (id === config.id) return sendToPages(...rest);
            const callback = typeof rest[rest.length - 1] === 'function' ? rest.pop() : null;
            return answer(Promise.reject(new Error(NO_RECEIVER)), callback);
        },
        connect: (...args) => {
            const name = (args.find(a => a && typeof a === 'object') || {}).name;
            return typeof args[0] === 'string' && args[0] !== config.id ? openPort(null, name) : openPort('runtime', name);
        },
        onMessage: event(listeners.message),
        onConnect: event(listeners.connect),
        get lastError() { return lastError; },
    };
    const resolved = value => (...args) => answer(Promise.resolve(value), typeof args[args.length - 1] === 'function' ? args.pop() : null);
    const chrome = { runtime, i18n: { getMessage, getUILanguage: () => config.locale, getAcceptLanguages: resolved([config.locale]) } };
    if (config.storage) {
        const area = name => ({
            ...Object.fromEntries(['get', 'set', 'remove', 'clear', 'getBytesInUse'].map(op => [op, api('storage.' + name + '.' + op)])),
            onChanged: event(areaChanged.get(name)),
        });
        const managed = { get: api('storage.managed.get'), onChanged: event(areaChanged.get('managed')) };
        chrome.storage = { local: area('local'), sync: area('sync'), managed, onChanged: event(listeners.changed) };
        if (config.page) chrome.storage.session = area('session');
    }
    if (config.page) {
        Object.assign(runtime, { getPlatformInfo: api('runtime.getPlatformInfo'), openOptionsPage: api('runtime.openOptionsPage'), setUninstallURL: resolved(undefined), onInstalled: event(listeners.installed), onStartup: event(listeners.startup) });
        chrome.tabs = {
            query: api('tabs.query'),
            get: api('tabs.get'),
            getCurrent: api('tabs.getCurrent'),
            create: api('tabs.create'),
            update: api('tabs.update'),
            remove: api('tabs.remove'),
            reload: api('tabs.reload'),
            sendMessage: api('tabs.sendMessage'),
            connect: (tab, info) => openPort('tabs', (info || {}).name, tab, info && info.frameId),
        };
        for (const [name, set] of tabEvents) chrome.tabs[name.slice(5)] = event(set);
        chrome.action = {
            setBadgeText: api('action.setBadgeText'),
            setBadgeBackgroundColor: api('action.setBadgeBackgroundColor'),
            setTitle: api('action.setTitle'),
            setPopup: api('action.setPopup'),
            setIcon: api('action.setIcon'),
            getBadgeText: api('action.getBadgeText'),
            getBadgeBackgroundColor: api('action.getBadgeBackgroundColor'),
            setBadgeTextColor: api('action.setBadgeTextColor'),
            getBadgeTextColor: api('action.getBadgeTextColor'),
            getTitle: api('action.getTitle'),
            getPopup: api('action.getPopup'),
            enable: api('action.enable'),
            disable: api('action.disable'),
            isEnabled: api('action.isEnabled'),
            onClicked: event(listeners.clicked),
        };
        chrome.commands = { getAll: api('commands.getAll'), onCommand: event(pageEvents.get('commands.onCommand')) };
        if (config.contextMenus) {
            let menuNext = 1;
            const own = (props, id) => {
                const p = Object.assign({}, props);
                if (typeof p.onclick === 'function') menuClicks.set(String(id === undefined ? p.id : id), p.onclick);
                delete p.onclick;
                return p;
            };
            chrome.contextMenus = {
                create: (props, callback) => {
                    const p = Object.assign({}, props);
                    if (p.id === undefined) p.id = menuNext++;
                    answer(send('contextMenus.create', [own(p)]), typeof callback === 'function' ? callback : () => {});
                    return p.id;
                },
                update: (id, props, ...rest) => api('contextMenus.update')(id, own(props, id), ...rest),
                remove: (id, ...rest) => { menuClicks.delete(String(id)); return api('contextMenus.remove')(id, ...rest); },
                removeAll: (...rest) => { menuClicks.clear(); return api('contextMenus.removeAll')(...rest); },
                onClicked: event(pageEvents.get('contextMenus.onClicked')),
                ACTION_MENU_TOP_LEVEL_LIMIT: 6,
            };
        }
        if (config.scripting) {
            const ops = ['registerContentScripts', 'getRegisteredContentScripts', 'unregisterContentScripts', 'updateContentScripts', 'insertCSS', 'removeCSS'];
            chrome.scripting = Object.fromEntries(ops.map(op => [op, api('scripting.' + op)]));
            const execute = api('scripting.executeScript');
            chrome.scripting.executeScript = (details, ...rest) => {
                const d = Object.assign({}, details);
                const func = d.func || d.function;
                delete d.function;
                if (typeof func === 'function') d.func = source(func);
                return execute(d, ...rest);
            };
        }
        chrome.windows = Object.fromEntries(['getCurrent', 'getAll', 'get', 'getLastFocused', 'create', 'remove'].map(op => [op, api('windows.' + op)]));
        Object.assign(chrome.windows, { WINDOW_ID_NONE: -1, WINDOW_ID_CURRENT: -2, onCreated: event(new Set()), onRemoved: event(new Set()), onFocusChanged: event(new Set()), onBoundsChanged: event(new Set()) });
        if (config.dnr) {
            const ops = ['getEnabledRulesets', 'updateEnabledRulesets', 'getDynamicRules', 'updateDynamicRules', 'getSessionRules', 'updateSessionRules', 'isRegexSupported', 'getAvailableStaticRuleCount', 'getMatchedRules'];
            chrome.declarativeNetRequest = Object.fromEntries(ops.map(op => [op, api('declarativeNetRequest.' + op)]));
            const [rules, regexes, rulesets] = config.dnrLimits;
            Object.assign(chrome.declarativeNetRequest, {
                setExtensionActionOptions: resolved(undefined),
                onRuleMatchedDebug: event(new Set()),
                MAX_NUMBER_OF_DYNAMIC_RULES: rules,
                MAX_NUMBER_OF_SESSION_RULES: rules,
                GUARANTEED_MINIMUM_STATIC_RULES: rules,
                MAX_NUMBER_OF_REGEX_RULES: regexes,
                MAX_NUMBER_OF_ENABLED_STATIC_RULESETS: rulesets,
                DYNAMIC_RULESET_ID: '_dynamic',
                SESSION_RULESET_ID: '_session',
            });
        }
        if (config.fontSettings) chrome.fontSettings = { getFontList: resolved([]) };
        if (config.alarms) {
            chrome.alarms = Object.fromEntries(['create', 'get', 'getAll', 'clear', 'clearAll'].map(op => [op, api('alarms.' + op)]));
            chrome.alarms.onAlarm = event(alarmEvents.get('alarms.onAlarm'));
        }
        const apis = Array.isArray(config.apis) ? config.apis : [];
        const namespace = (name, ops, events) => {
            if (!apis.includes(name)) return;
            chrome[name] = Object.fromEntries(ops.map(op => [op, api(name + '.' + op)]));
            for (const e of events) chrome[name][e] = event(pageEvents.get(name + '.' + e));
        };
        namespace('webNavigation', ['getFrame', 'getAllFrames'], navEvents);
        namespace('notifications', ['create', 'update', 'clear', 'getAll', 'getPermissionLevel'], ['onClicked', 'onClosed', 'onButtonClicked']);
        namespace('sidePanel', ['setOptions', 'getOptions', 'setPanelBehavior', 'getPanelBehavior', 'open'], []);
        namespace('cookies', ['get', 'getAll', 'set', 'remove', 'getAllCookieStores'], []);
        namespace('downloads', ['download', 'search'], ['onChanged', 'onCreated', 'onErased']);
        namespace('identity', ['launchWebAuthFlow', 'getRedirectURL'], []);
        namespace('offscreen', ['createDocument', 'closeDocument', 'hasDocument'], []);
        if (chrome.offscreen) chrome.offscreen.Reason = Object.fromEntries(['TESTING', 'AUDIO_PLAYBACK', 'IFRAME_SCRIPTING', 'DOM_SCRAPING', 'BLOBS', 'DOM_PARSER', 'USER_MEDIA', 'DISPLAY_MEDIA', 'WEB_RTC', 'CLIPBOARD', 'LOCAL_STORAGE', 'WORKERS', 'BATTERY_STATUS', 'MATCH_MEDIA', 'GEOLOCATION'].map(r => [r, r]));
        if (chrome.cookies) chrome.cookies.onChanged = event(new Set());
        if (chrome.identity) chrome.identity.getRedirectURL = path => 'https://' + config.id + '.chromiumapp.org/' + String(path || '').replace(/^\/+/, '');
        chrome.permissions = Object.fromEntries(['request', 'contains', 'getAll', 'remove'].map(op => [op, api('permissions.' + op)]));
        chrome.permissions.onAdded = event(pageEvents.get('permissions.onAdded'));
        chrome.permissions.onRemoved = event(pageEvents.get('permissions.onRemoved'));
        globalThis.addEventListener('load', () => post(JSON.stringify({ id: null, call: 'ready', args: [] })), { once: true });
    }
    globalThis.chrome = chrome;
    globalThis.browser = chrome;
})
