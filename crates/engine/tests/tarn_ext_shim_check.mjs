// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import fs from 'fs';
import vm from 'vm';
const src = fs.readFileSync(process.argv[2], 'utf8');
let ok = true;
const check = (c, m) => { if (!c) { ok = false; console.log('FAIL', m) } };
const posted = [];
const listeners = {};
let postsFail = false;
const ctx = { __tarnExtPost: json => { if (postsFail) throw new Error('down'); posted.push(JSON.parse(json)) }, addEventListener: (type, f) => { listeners[type] = f }, console };
vm.createContext(ctx);
vm.runInContext(src, ctx);
const run = code => vm.runInContext(code, ctx);
const receive = message => run('__tarnExtReceive')(JSON.stringify(message));
const last = () => posted[posted.length - 1];

check(!('__tarnExtPost' in ctx), 'the bridge global is deleted');
check(typeof listeners.load === 'function', 'load listener');
listeners.load();
check(last().call === 'ready', 'ready after load');

const answer = run('chrome.runtime.sendMessage({a: 1})');
check(last().call === 'runtime.sendMessage' && last().args[0].a === 1, 'call posted');
receive({ id: last().id, result: 5 });
check(await answer === 5, 'call resolves');

run('var seen = "unset"; chrome.runtime.sendMessage(1, () => { seen = chrome.runtime.lastError && chrome.runtime.lastError.message })');
receive({ id: last().id, error: 'nope' });
await new Promise(r => setImmediate(r));
check(run('seen') === 'nope' && run('chrome.runtime.lastError') === undefined, 'callback sees lastError only inside it');

run('chrome.runtime.onMessage.addListener((m, s, respond) => { respond({ got: m }) })');
receive({ event: 'runtime.onMessage', delivery: 7, message: 'hi', sender: {} });
check(last().call === 'reply' && last().args[0] === 7 && last().args[1].got === 'hi', 'onMessage replies');

run('var changes; chrome.storage.onChanged.addListener((c, area) => { changes = [c, area] })');
receive({ event: 'storage.onChanged', changes: { k: { newValue: 1 } }, area: 'sync' });
check(run('changes')[1] === 'sync', 'onChanged names the area');
check(['local', 'sync', 'session', 'managed'].every(a => run('chrome.storage.' + a)) && run('chrome.storage.managed.set') === undefined, 'storage areas');

run('var lifecycle = []; chrome.runtime.onInstalled.addListener(d => lifecycle.push(d.reason)); chrome.runtime.onStartup.addListener(() => lifecycle.push("startup"))');
receive({ event: 'runtime.onInstalled', details: { reason: 'install' } });
receive({ event: 'runtime.onStartup' });
check(run('lifecycle.join()') === 'install,startup', 'lifecycle events fire');
run('chrome.runtime.getPlatformInfo()');
check(last().call === 'runtime.getPlatformInfo', 'getPlatformInfo posts');

run('var got = [], seen = []; var port = chrome.runtime.connect({ name: "chat" }); port.onMessage.addListener(m => got.push(m)); port.onDisconnect.addListener(() => seen.push(chrome.runtime.lastError && chrome.runtime.lastError.message))');
const open = last();
check(open.call === 'port.open' && open.args[0] < 0 && open.args[1] === 'runtime' && open.args[2] === 'chat', 'port.open posted ' + JSON.stringify(open));
receive({ event: 'port.onMessage', port: open.args[0], message: 'hi' });
run('port.postMessage({ x: 1 })');
check(run('got.join()') === 'hi' && last().call === 'port.post' && last().args[0] === open.args[0] && last().args[1].x === 1, 'port carries messages both ways');
receive({ event: 'port.onDisconnect', port: open.args[0], error: 'gone' });
check(run('seen.join()') === 'gone' && run('chrome.runtime.lastError') === undefined, 'port disconnects with its error');
check(run('try { port.postMessage(1); "sent" } catch (e) { "threw" }') === 'threw', 'a disconnected port refuses messages');

receive({ event: 'runtime.onConnect', port: 6, name: 'n', sender: {} });
check(last().call === 'port.disconnect' && last().args[0] === 6 && last().args[1] === true, 'a port without a listener is refused');
run('var accepted; chrome.runtime.onConnect.addListener(p => { accepted = p; p.onMessage.addListener(m => p.postMessage({ echo: m })) })');
receive({ event: 'runtime.onConnect', port: 7, name: 'n', sender: {} });
receive({ event: 'port.onMessage', port: 7, message: 'ping' });
check(last().call === 'port.post' && last().args[0] === 7 && last().args[1].echo === 'ping', 'accepted port answers');
run('accepted.disconnect()');
check(last().call === 'port.disconnect' && last().args[0] === 7, 'accepted port disconnects');

run('var refused = []; function watch(p) { p.onDisconnect.addListener(() => refused.push(chrome.runtime.lastError && chrome.runtime.lastError.message)); return p }');
const before = posted.length;
run('watch(chrome.runtime.connect("other-extension-id", { name: "chat" }))');
check(posted.length === before && run('refused.length') === 0, 'a port to another extension posts nothing and disconnects only after the caller can listen');
await new Promise(r => setImmediate(r));
check(run('refused.join()').startsWith('Could not establish connection'), 'a port to another extension disconnects with an error');
run('chrome.runtime.connect(chrome.runtime.id, { name: "own" })');
check(last().call === 'port.open' && last().args[2] === 'own', 'the own id still connects');
postsFail = true;
run('watch(chrome.runtime.connect({ name: "down" }))');
postsFail = false;
await new Promise(r => setImmediate(r));
check(run('refused.length') === 2, 'a port the bridge could not open disconnects too');

run('chrome.runtime.sendMessage(chrome.runtime.id, { own: 1 })');
check(last().call === 'runtime.sendMessage' && last().args.length === 1 && last().args[0].own === 1, 'sendMessage with the own id sends the message, not the id');
run('chrome.runtime.sendMessage("a string message")');
check(last().args[0] === 'a string message', 'a lone string is the message');
const sentBefore = posted.length;
run('var foreign; chrome.runtime.sendMessage("other-extension-id", { x: 1 }).catch(e => { foreign = e.message })');
await new Promise(r => setImmediate(r));
check(posted.length === sentBefore && run('foreign').startsWith('Could not establish connection'), 'a message to another extension is refused');

run('chrome.tabs.connect(5, { name: "t", frameId: 2 })');
check(last().call === 'port.open' && last().args.slice(1).join() === 'tabs,t,5,2', 'tabs.connect names its target');

run('var tabLog = []; chrome.tabs.onCreated.addListener(t => tabLog.push("created" + t.id)); chrome.tabs.onUpdated.addListener((id, change, t) => tabLog.push("updated" + id + change.title + t.id)); chrome.tabs.onActivated.addListener(a => tabLog.push("activated" + a.tabId)); chrome.tabs.onRemoved.addListener((id, info) => tabLog.push("removed" + id + info.isWindowClosing))');
receive({ event: 'tabs.onCreated', args: [{ id: 3 }] });
receive({ event: 'tabs.onUpdated', args: [3, { title: 'T' }, { id: 3 }] });
receive({ event: 'tabs.onActivated', args: [{ tabId: 3 }] });
receive({ event: 'tabs.onRemoved', args: [3, { isWindowClosing: false }] });
check(run('tabLog.join()') === 'created3,updated3T3,activated3,removed3false', 'tab events fire with their arguments');
run('chrome.tabs.update(3, { active: true }); chrome.tabs.reload(3); chrome.tabs.remove([3])');
check(posted.slice(-3).map(p => p.call).join() === 'tabs.update,tabs.reload,tabs.remove', 'tabs write calls post');
run('var fired = []; chrome.alarms.onAlarm.addListener(a => fired.push(a.name)); chrome.alarms.create("tick", { delayInMinutes: 1 }); chrome.alarms.clearAll()');
check(posted.slice(-2).map(p => p.call).join() === 'alarms.create,alarms.clearAll' && posted.slice(-2)[0].args[0] === 'tick', 'alarms post');
receive({ event: 'alarms.onAlarm', args: [{ name: 'tick' }] });
check(run('fired.join()') === 'tick', 'onAlarm fires');
run('chrome.runtime.openOptionsPage(); chrome.action.setPopup({ popup: "p.html" }); chrome.action.setIcon({ path: "i.png" }); chrome.action.getBadgeText({}); chrome.action.getTitle({}); chrome.action.getBadgeBackgroundColor({})');
check(posted.slice(-6).map(p => p.call).join() === 'runtime.openOptionsPage,action.setPopup,action.setIcon,action.getBadgeText,action.getTitle,action.getBadgeBackgroundColor', 'options and action calls post');
run('chrome.tabs.get(3)');
check(last().call === 'tabs.get' && last().args[0] === 3, 'tabs.get posts');

run('var areaSeen = []; chrome.storage.local.onChanged.addListener(c => areaSeen.push("local" + Object.keys(c))); chrome.storage.sync.onChanged.addListener(c => areaSeen.push("sync" + Object.keys(c)))');
receive({ event: 'storage.onChanged', changes: { k: { newValue: 1 } }, area: 'local' });
check(run('areaSeen.join()') === 'localk' && run('changes')[1] === 'local', 'an area\'s onChanged fires with storage.onChanged, only for its area');

const quiet = posted.length;
const uninstall = run('chrome.runtime.setUninstallURL("https://example.com/bye")');
check(await uninstall === undefined && posted.length === quiet, 'setUninstallURL resolves and sends nothing');
const languages = run('chrome.i18n.getAcceptLanguages()');
check((await languages).join() === 'en' && posted.length === quiet, 'getAcceptLanguages answers the UI locale without a call');
run('var langs; chrome.i18n.getAcceptLanguages(l => { langs = l })');
await new Promise(r => setImmediate(r));
check(run('langs.join()') === 'en', 'getAcceptLanguages takes a callback');

run('chrome.action.disable(3); chrome.action.enable(); chrome.action.isEnabled(3); chrome.action.getPopup({}); chrome.action.setBadgeTextColor({ color: "#fff" }); chrome.action.getBadgeTextColor({})');
check(posted.slice(-6).map(p => p.call).join() === 'action.disable,action.enable,action.isEnabled,action.getPopup,action.setBadgeTextColor,action.getBadgeTextColor', 'the other action calls post');
check(posted.slice(-6)[0].args[0] === 3, 'action.disable names its tab');

const menuId = run('var clicks = []; chrome.contextMenus.onClicked.addListener((info, tab) => clicks.push(info.menuItemId + ":" + tab.id)); chrome.contextMenus.create({ title: "Look up", contexts: ["selection"], onclick: info => clicks.push("own:" + info.menuItemId) })');
check(menuId === 1 && last().call === 'contextMenus.create' && last().args[0].id === 1 && !('onclick' in last().args[0]), 'contextMenus.create gives its id at once and keeps onclick');
check(run('chrome.contextMenus.create({ id: "x", title: "X" })') === 'x', 'an own id is kept');
receive({ event: 'contextMenus.onClicked', args: [{ menuItemId: 1 }, { id: 4 }] });
check(run('clicks.join()') === 'own:1,1:4', 'a click reaches onclick and onClicked');
run('chrome.contextMenus.remove(1); chrome.contextMenus.removeAll()');
check(posted.slice(-2).map(p => p.call).join() === 'contextMenus.remove,contextMenus.removeAll', 'remove calls post');
run('var commands = []; chrome.commands.onCommand.addListener((name, tab) => commands.push(name + ":" + (tab && tab.id)))');
receive({ event: 'commands.onCommand', args: ['toggle', { id: 2 }] });
check(run('commands.join()') === 'toggle:2', 'onCommand fires with its tab');
run('chrome.commands.getAll(); chrome.scripting.registerContentScripts([{ id: "a", matches: ["https://a.test/*"], js: ["a.js"] }])');
check(posted.slice(-2).map(p => p.call).join() === 'commands.getAll,scripting.registerContentScripts', 'commands and scripting post');

run('var nav = []; chrome.webNavigation.onCompleted.addListener(d => nav.push(d.tabId + ":" + d.frameId)); chrome.notifications.onClicked.addListener(id => nav.push("note:" + id)); chrome.downloads.onChanged.addListener(d => nav.push("dl:" + d.id))');
receive({ event: 'webNavigation.onCompleted', args: [{ tabId: 3, frameId: 0 }] });
receive({ event: 'notifications.onClicked', args: ['n1'] });
receive({ event: 'downloads.onChanged', args: [{ id: 9 }] });
check(run('nav.join()') === '3:0,note:n1,dl:9', 'webNavigation, notifications and downloads events fire');
run('chrome.webNavigation.getAllFrames({ tabId: 3 }); chrome.notifications.create("n", { type: "basic", title: "T", message: "M" }); chrome.sidePanel.open({}); chrome.cookies.get({ url: "https://a.test/", name: "c" }); chrome.downloads.download({ url: "https://a.test/f" }); chrome.identity.launchWebAuthFlow({ url: "https://a.test/auth", interactive: true })');
check(posted.slice(-6).map(p => p.call).join() === 'webNavigation.getAllFrames,notifications.create,sidePanel.open,cookies.get,downloads.download,identity.launchWebAuthFlow', 'the switched APIs post');
check(run('chrome.identity.getRedirectURL("cb")') === 'https://abc.chromiumapp.org/cb', 'getRedirectURL names the own chromiumapp.org host');

console.log(ok ? 'ALL OK' : 'FAILED');
process.exit(ok ? 0 : 1);
