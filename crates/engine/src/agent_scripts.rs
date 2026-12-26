// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an AI agent does on a page (S31), as async function bodies for the engine's isolated
//! world, the same on every engine. Element numbers live only in that world and only for the
//! latest snapshot; an element keeps its number in later snapshots of its document. Values of
//! password, payment and one-time-code fields are never read out, also once a page switches such
//! a field to plain text, password fields are never typed into, and a click, submit or Enter while such a field holds a
//! value answers `confirm` until the user allows it. Fields inside cross-origin frames (hosted
//! card fields) are out of reach of the isolated world and so not seen.

use base64::Engine as _;

use crate::handover::js_string;

pub const MAX_ELEMENTS: usize = 400;
/// How long a page must stay unchanged before what an action did is read.
const QUIET_MS: u32 = 150;
/// A page that never stays quiet, such as one with an animation, is read this long after it loaded.
const RESTLESS_MS: u32 = 1000;
const MAX_SHOWN_CHARS: usize = 1_000_000;
/// The most of one name, title or address a snapshot hands over; the core cuts it to its own limit
/// once secrets in it are hidden (`browser_core::agent::snapshot::clip`).
const MAX_PIECE_CHARS: usize = 8192;

/// Whether a page-started main-frame navigation of an agent's tab may go to a URL; a refused one
/// is cancelled before any request and reported as `Event::AgentHeld`.
pub type Gate = std::rc::Rc<dyn Fn(&url::Url) -> bool>;

#[derive(Clone, Debug, PartialEq)]
pub enum Act<'a> {
    Click,
    Type {
        text: &'a str,
        submit: bool,
    },
    Select(&'a str),
    /// A key name or one character, with the modifiers held while it is pressed.
    Key {
        key: &'a str,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    /// Send hover events to the element, for menus and tooltips a page's scripts open; CSS `:hover`
    /// does not follow script events.
    Hover,
    /// Fill several fields of the latest snapshot at once, then submit the form of the last text
    /// field filled when `submit` is true; a checkbox or radio takes "true" or "false".
    Fill {
        fields: &'a [(u32, String)],
        submit: bool,
    },
    Scroll {
        down: bool,
    },
    /// Submit the form of a field the agent already typed into, after the user allowed it.
    Submit,
    /// Put a secret the agent cannot read into a text field, which then counts as a secret field.
    Paste(&'a str),
    /// Click at, or with `to` drag from, a point of the tab's latest screenshot, `width` pixels
    /// wide and taken of the document `doc`.
    Point {
        x: u32,
        y: u32,
        to: Option<(u32, u32)>,
        width: u32,
        doc: &'a str,
    },
    /// Put a file the user allowed into a file field; `data` is its bytes in base64.
    Upload {
        name: &'a str,
        mime: &'a str,
        data: &'a str,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentScript<'a> {
    Snapshot {
        signed_in: bool,
    },
    /// A `Snapshot` once the page has loaded and stayed unchanged for a moment, at most `ms` later;
    /// with `change`, once it changed since the last snapshot, or "same" when it did not.
    Look {
        signed_in: bool,
        change: bool,
        ms: u32,
    },
    /// `target` 0 is the focused element, or the page for `Scroll`.
    Act {
        target: u32,
        act: Act<'a>,
        confirmed: bool,
        submits: bool,
        /// The user chose Allow All for the session: nothing asks.
        trusted: bool,
    },
    /// Answers "1" once the document has loaded and, when given, shows `text`, then followed by the
    /// page's text around it, so the core can tell a match inside a secret.
    Wait {
        text: Option<&'a str>,
    },
    /// Answers "1:" while a password, payment or one-time-code field holds a value, "2:" when the
    /// page shows more text than `MAX_SHOWN_CHARS`, else "0:", followed by the text the page shows,
    /// `\u{3}` and a token of the document, which a new document does not share, and of its
    /// viewport size and scroll position.
    Sensitive {
        signed_in: bool,
    },
}

const COMMON: &str = r"const st = window.__tarnAgent || (window.__tarnAgent = { next: 1, map: new Map(), doc: Math.random().toString(36).slice(2) + Date.now().toString(36) });
st.secret = st.secret || new WeakSet();
st.password = st.password || new WeakSet();
st.filled = st.filled || new WeakMap();
st.pasted = st.pasted || new WeakSet();
if (!st.hiding) { st.hiding = true; addEventListener('pagehide', () => { st.doc = Math.random().toString(36).slice(2) + Date.now().toString(36); }, true); }
if (st.moves === undefined) { st.moves = 0; st.moved = () => { st.moves++; }; st.watched = new WeakSet(); st.seen = 0; addEventListener('resize', st.moved); }
if (!st.observer) {
    st.count = st.changed = 0;
    st.observer = new MutationObserver(() => { st.count++; st.changed = performance.now(); });
    addEventListener('beforeunload', () => { st.leaving = performance.now(); });
}
const shadowRoots = [];
const watch = root => { if (!st.watched.has(root)) { st.watched.add(root); st.seen++; st.observer.observe(root, { subtree: true, childList: true, characterData: true, attributeFilter: ['aria-expanded', 'aria-hidden', 'class', 'disabled', 'hidden', 'open'] }); root.addEventListener('scroll', st.moved, true); } for (const host of root.querySelectorAll('*')) if (host.shadowRoot) { shadowRoots.push(host.shadowRoot); watch(host.shadowRoot); } };
watch(document);
const sensitive = el => {
    if (!el) return false;
    if (el.type === 'password') st.password.add(el);
    if (st.secret.has(el)) return true;
    if (!/^(input|select)$/.test(el.localName)) return false;
    const auto = el.getAttribute('autocomplete') || '', named = (el.getAttribute('name') || '') + ' ' + el.id;
    const password = el.type === 'password' || /(^|\s)(current|new)-password/i.test(auto) || /pass|pwd/i.test(named);
    const hit = password || /(^|\s)(cc-|one-time-code)/i.test(auto) || /cvc|cvv|otp/i.test(named);
    if (hit) st.secret.add(el);
    if (password) st.password.add(el);
    return hit;
};
const VIEW = () => [innerWidth, innerHeight, scrollX, scrollY, st.moves + ':' + st.seen + ':' + shadowRoots.length].join();
const up = el => el.assignedSlot || el.parentElement || (el.getRootNode() instanceof ShadowRoot ? el.getRootNode().host : null);
const composedClosest = (el, sel) => { for (let e = el; e; e = up(e)) if (e.matches(sel)) return e; return null; };
const ours = el => st.filled.has(el) && st.filled.get(el) === el.value;
const userField = el => /^(input|select|textarea)$/.test(el.localName) && !(el.localName === 'input' && /^(checkbox|radio|submit|button|reset|image|file|range|color|hidden)$/.test(el.type)) && !ours(el);
const foreignFrame = (root = document) => [...root.querySelectorAll('iframe,frame')].some(f => { let d = null; try { d = f.contentDocument; } catch (e) {} return !d || foreignFrame(d); });
const filledSensitive = (also) => {
    let seen = false;
    const walk = root => {
        for (const el of root.querySelectorAll('input,select,textarea')) if ((sensitive(el) || (also && also(el))) && el.value) seen = true;
        for (const host of root.querySelectorAll('*')) if (host.shadowRoot) walk(host.shadowRoot);
        for (const frame of root.querySelectorAll('iframe,frame')) { try { if (frame.contentDocument) walk(frame.contentDocument); } catch (e) {} }
    };
    walk(document);
    return seen;
};";

const LOOK: &str = r"const since = performance.now(), looked = st.looked;
let first;
await new Promise(done => {
    const step = () => {
        const now = performance.now(), waited = now - since, leaving = st.leaving !== undefined && now - st.leaving < 1500;
        if (document.readyState === 'complete' && st.loaded === undefined) st.loaded = now;
        const ready = st.loaded !== undefined && !leaving && (!change || st.count !== looked);
        if (ready && first === undefined) first = now;
        if (waited >= MS || (ready && (now - Math.max(since, st.changed) >= QUIET || now - first >= RESTLESS))) done();
        else setTimeout(step, 50);
    };
    step();
});
if (change && st.count === looked) return 'same';
const unloading = st.leaving !== undefined && performance.now() - st.leaving < 10000 ? '\u0005' : '';";

const SNAPSHOT: &str = r"st.map = new Map();
st.looked = st.count;
st.ids = st.ids || new WeakMap();
const SEL = 'a[href],button,input:not([type=hidden]),select,textarea,summary,[contenteditable=true],[contenteditable=\x22\x22],[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=option],[role=switch],[role=combobox],[role=textbox],[role=searchbox],[onclick],[tabindex]:not([tabindex=\x22-1\x22])';
const found = [];
const walk = root => { for (const el of root.querySelectorAll(SEL)) found.push(el); for (const host of root.querySelectorAll('*')) if (host.shadowRoot) walk(host.shadowRoot); };
walk(document);
const onScreen = el => { const r = el.getBoundingClientRect(); return r.bottom >= 0 && r.top <= innerHeight && r.right >= 0 && r.left <= innerWidth; };
const near = [], far = [];
for (const el of found) (onScreen(el) ? near : far).push(el);
const tidy = s => (s || '').replace(/[\u0000-\u001f\u007f\u200b-\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g, ' ').replace(/\s+/g, ' ').trim();
const clean = (s, n) => { const t = tidy(s); return t.length <= n ? t : '\u0002' + n + '\u0003' + t.slice(0, PIECE) + '\u0004'; };
const roles = { a: 'link', button: 'button', select: 'combobox', textarea: 'textbox', summary: 'button' };
const inputRoles = { checkbox: 'checkbox', radio: 'radio', submit: 'button', button: 'button', reset: 'button', image: 'button', range: 'slider', file: 'file' };
const roleOf = el => el.getAttribute('role') || roles[el.localName] || (el.localName === 'input' ? (inputRoles[el.type] || 'textbox') : (el.isContentEditable ? 'textbox' : 'clickable'));
const nameOf = el => clean(el.getAttribute('aria-label') || (el.labels && el.labels[0] && el.labels[0].innerText) || el.getAttribute('placeholder') || el.getAttribute('title') || el.getAttribute('alt') || (el.localName === 'input' && /^(submit|button|reset)$/.test(el.type) && !sensitive(el) ? el.value : '') || (signedIn && (el.isContentEditable || el.localName === 'textarea' || /^(textbox|searchbox|combobox)$/.test(el.getAttribute('role') || '')) ? '' : el.innerText || el.textContent), 120);
const lines = ['Document: ' + st.doc, 'Address: ' + location.href, 'Title: ' + clean(document.title, 200), 'Scrolled: ' + Math.round(scrollY) + ' of ' + Math.max(0, document.documentElement.scrollHeight - innerHeight), 'Elements:'];
let n = 0;
for (const el of near.concat(far)) {
    if (n >= MAX) { lines.push('[more elements not listed; scroll and snapshot again]'); break; }
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0 || (el.checkVisibility && !el.checkVisibility({ visibilityProperty: true }))) continue;
    const id = st.ids.get(el) || st.next++;
    st.ids.set(el, id);
    st.map.set(id, new WeakRef(el));
    n++;
    const role = roleOf(el);
    let line = '[' + id + '] ' + role + ' \x22' + nameOf(el) + '\x22';
    if (sensitive(el)) line += el.value ? ' value=(hidden)' : ' empty';
    else if (role === 'checkbox' || role === 'radio') line += el.checked || el.getAttribute('aria-checked') === 'true' ? ' checked' : ' unchecked';
    else if (signedIn && el.localName === 'select' && !ours(el)) line += ' value=(hidden) options=' + [...el.options].slice(0, 20).map(o => clean(o.label, 40)).join('|');
    else if (signedIn && role === 'textbox' && el.localName !== 'div' && !ours(el)) line += el.value ? ' value=(hidden)' : ' empty';
    else if (el.localName === 'select') line += ' value=\x22' + clean(el.selectedOptions[0] ? el.selectedOptions[0].label : '', 80) + '\x22 options=' + [...el.options].slice(0, 20).map(o => clean(o.label, 40)).join('|');
    else if (role === 'textbox' && el.localName !== 'div') line += ' value=\x22' + clean(el.value, 200) + '\x22';
    if (el.localName === 'a') line += ' -> ' + clean(el.href, 200);
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') line += ' disabled';
    if (r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) line += ' offscreen';
    lines.push(line);
}
if (filledSensitive()) lines.push('Note: a password or payment field holds a value; Tarn asks the user before any click, submit or Enter here.');
return lines.join('\n');";

/// `shown`: the text a screenshot would show, with each field's label next to its value, or null
/// when it is too long to check.
const SHOWN: &str = r"const parts = [];
const read = root => {
    for (const el of root.body ? [root.body] : root.children) if (!/^(style|script|template)$/.test(el.localName)) parts.push(typeof el.innerText === 'string' ? el.innerText : el.textContent || '');
    for (const el of root.querySelectorAll('input:not([type=hidden]),textarea,svg')) {
        if (el.localName === 'svg') parts.push(el.textContent || '');
        else parts.push([el.labels && el.labels[0] ? el.labels[0].innerText : '', el.getAttribute('aria-label') || '', el.placeholder || '', el.value || ''].join(' '));
    }
    for (const host of root.querySelectorAll('*')) if (host.shadowRoot) read(host.shadowRoot);
    for (const frame of root.querySelectorAll('iframe,frame')) { try { if (frame.contentDocument) read(frame.contentDocument); } catch (e) {} }
};
read(document);
const joined = parts.join('\n');
const shown = joined.length > LIMIT ? null : joined;";

const ACT: &str = r"const asked = st.typed && st.typed.deref();
const el = act.kind === 'point' || act.kind === 'fill' ? document.documentElement : target === 0 ? (confirmed ? asked : (document.activeElement || document.body)) : (st.map.get(target) && st.map.get(target).deref());
if (!el || !el.isConnected || (act.kind !== 'point' && act.kind !== 'fill' && target === 0 && confirmed && el !== document.activeElement)) return 'stale';
const secretFilled = filledSensitive();
const guard = (submitting) => !confirmed && !trusted && (secretFilled || (submits && submitting));
const submitter = el => { const c = composedClosest(el, 'button,input[type=submit],input[type=image]'); if (!c || !(c.form || composedClosest(c, 'form'))) return false; const t = (c.getAttribute('type') || '').toLowerCase(); return c.localName !== 'button' || (t !== 'button' && t !== 'reset'); };
const ask = () => { st.typed = new WeakRef(el); return 'confirm'; };
const flash = el => { if (!el.style) return; const before = el.style.outline; el.style.outline = '3px solid #ff9500'; setTimeout(() => { el.style.outline = before; }, 700); };
const center = el => { const r = el.getBoundingClientRect(); return { clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }; };
const fire = (el, type, init) => el.dispatchEvent(new (type.startsWith('pointer') ? PointerEvent : type.startsWith('key') ? KeyboardEvent : MouseEvent)(type, Object.assign({ bubbles: true, cancelable: true, composed: true, view: window }, init)));
const setValue = (el, value, ours) => {
    const proto = el.localName === 'textarea' ? HTMLTextAreaElement.prototype : el.localName === 'select' ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, value);
    const set = el.value;
    if (ours) { st.filled.set(el, set); st.pasted.delete(el); }
    el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
};
const submit = el => { const form = el.form || el.closest('form'); if (!form) return false; if (form.requestSubmit) form.requestSubmit(); else form.submit(); return true; };
const editable = el => el.isContentEditable || el.localName === 'textarea' || (el.localName === 'input' && !/^(checkbox|radio|submit|button|reset|image|file|range|color|hidden)$/.test(el.type));
const focusables = () => [...document.querySelectorAll('a[href],button,input:not([type=hidden]),select,textarea,[tabindex]:not([tabindex=\x22-1\x22]),[contenteditable=true]')].filter(e => !e.disabled && e.getBoundingClientRect().width > 0);
let caught = false;
const catcher = e => { if (submits && !confirmed && !trusted) { e.preventDefault(); e.stopImmediatePropagation(); caught = true; } };
const run = () => { switch (act.kind) {
    case 'click': {
        if (guard(submitter(el))) return ask();
        el.scrollIntoView({ block: 'center', inline: 'center' });
        flash(el);
        const at = center(el);
        fire(el, 'pointerdown', Object.assign({ isPrimary: true, button: 0, buttons: 1 }, at));
        fire(el, 'mousedown', Object.assign({ button: 0, buttons: 1 }, at));
        if (el.focus) el.focus();
        fire(el, 'pointerup', Object.assign({ isPrimary: true, button: 0 }, at));
        fire(el, 'mouseup', Object.assign({ button: 0 }, at));
        el.click();
        return 'ok';
    }
    case 'point': {
        if (act.doc !== st.doc + '|' + VIEW()) return 'error:the page changed, scrolled or resized since the screenshot; take a new screenshot';
        const scale = innerWidth / act.width;
        const at = (x, y) => ({ clientX: x * scale, clientY: y * scale });
        const hit = p => {
            if (p.clientX >= innerWidth || p.clientY >= innerHeight) return null;
            let e = document.elementFromPoint(p.clientX, p.clientY);
            for (let inner; e && e.shadowRoot && (inner = e.shadowRoot.elementFromPoint(p.clientX, p.clientY)) && inner !== e;) e = inner;
            return e;
        };
        const from = at(act.x, act.y), to = act.to ? at(act.to[0], act.to[1]) : from;
        const start = hit(from), end = hit(to);
        if (!start || !end) return 'error:the point is outside the visible page; take a new screenshot';
        if ([start, end].some(e => /^(iframe|frame|embed|object)$/.test(e.localName))) return 'error:the point is inside a frame Tarn cannot reach';
        const asked = st.point && st.point.map(r => r.deref());
        if (confirmed && !(asked && asked[0] === start && asked[1] === end)) return 'error:the page changed since the user was asked; take a new screenshot';
        if (!confirmed) st.point = [new WeakRef(start), new WeakRef(end)];
        if (guard(submitter(start) || submitter(end))) return 'confirm';
        flash(start);
        const send = (t, p, kind, buttons) => {
            fire(t, 'pointer' + kind, Object.assign({ isPrimary: true, pointerId: 1, pointerType: 'mouse', button: kind === 'move' ? -1 : 0, buttons }, p));
            fire(t, 'mouse' + kind, Object.assign({ button: 0, buttons }, p));
        };
        send(start, from, 'down', 1);
        if (start.focus) start.focus({ preventScroll: true });
        // Steps of one CSS pixel (at most 2000), so a control that follows the pointer stays under it as with a mouse.
        const steps = act.to ? Math.min(2000, Math.max(1, Math.ceil(Math.hypot(to.clientX - from.clientX, to.clientY - from.clientY)))) : 0;
        for (let i = 1; i <= steps; i++) {
            const p = { clientX: from.clientX + (to.clientX - from.clientX) * i / steps, clientY: from.clientY + (to.clientY - from.clientY) * i / steps };
            send(hit(p) || end, p, 'move', 1);
        }
        const last = hit(to) || end;
        send(last === end || !submitter(last) ? last : end, to, 'up', 0);
        if (!act.to) fire(start, 'click', Object.assign({ button: 0, detail: 1 }, from));
        return 'ok';
    }
    case 'type': {
        if (sensitive(el) && st.password.has(el)) return 'refused:password';
        if (!editable(el) || el.readOnly || el.disabled) return 'error:not a text field';
        if (act.submit && guard(false)) return ask();
        el.scrollIntoView({ block: 'center' });
        flash(el);
        el.focus();
        if (el.isContentEditable) { document.execCommand('selectAll'); document.execCommand('insertText', false, act.text); }
        else setValue(el, act.text, true);
        if (act.submit && !confirmed && !trusted && (submits || filledSensitive())) { st.typed = new WeakRef(el); return 'confirm:typed'; }
        if (act.submit && !submit(el)) { fire(el, 'keydown', { key: 'Enter', code: 'Enter' }); fire(el, 'keyup', { key: 'Enter', code: 'Enter' }); }
        return 'ok';
    }
    case 'paste': {
        if (sensitive(el) && st.password.has(el)) return 'refused:password';
        if (!editable(el) || el.isContentEditable || el.localName === 'textarea' || el.readOnly || el.disabled) return 'error:not a one-line text field, the only kind Tarn pastes a secret into';
        el.scrollIntoView({ block: 'center' });
        flash(el);
        el.focus();
        if (sensitive(el) && st.password.has(el)) return 'refused:password';
        st.secret.add(el);
        st.pasted.add(el);
        setValue(el, act.text, false);
        return 'ok';
    }
    case 'submit': {
        const typed = st.typed && st.typed.deref();
        if (!typed || !typed.isConnected || typed !== el) return 'stale';
        if (guard(true)) return ask();
        if (!submit(typed)) { fire(typed, 'keydown', { key: 'Enter', code: 'Enter' }); fire(typed, 'keyup', { key: 'Enter', code: 'Enter' }); }
        return 'ok';
    }
    case 'select': {
        if (el.localName !== 'select') return 'error:not a select element';
        if (guard(false)) return ask();
        const want = act.value.trim().toLowerCase();
        const option = [...el.options].find(o => o.value === act.value) || [...el.options].find(o => o.label.trim().toLowerCase() === want);
        if (!option) return 'error:no such option';
        flash(el);
        setValue(el, option.value, true);
        return 'ok';
    }
    case 'key': {
        const key = act.key, plain = !act.ctrl && !act.alt && !act.meta;
        const ch = key === 'Space' ? ' ' : [...key].length === 1 ? key : null;
        const toggles = key === 'Space' && plain && !editable(el) && (/^(button|summary)$/.test(el.localName) || (el.localName === 'input' && /^(checkbox|radio|submit|button|reset|image)$/.test(el.type)));
        if (key === 'Enter' && guard(true)) return ask();
        if (toggles && guard(submitter(el))) return ask();
        if ((!plain || (ch && !editable(el))) && guard(false)) return ask();
        if (sensitive(el) && st.password.has(el) && (key === 'Backspace' || key === 'Delete' || ch)) return 'refused:password';
        if (st.pasted.has(el) && (key === 'Backspace' || key === 'Delete' || ch)) return 'error:the field holds a pasted secret, which can only be replaced as a whole; use type or paste';
        const code = ch === ' ' ? 'Space' : ch ? (/^[a-z]$/i.test(ch) ? 'Key' + ch.toUpperCase() : /^\d$/.test(ch) ? 'Digit' + ch : '') : key;
        const init = { key: ch || key, code, ctrlKey: act.ctrl, altKey: act.alt, shiftKey: act.shift, metaKey: act.meta };
        const splice = (text, step) => {
            let from = el.selectionStart, to = el.selectionEnd;
            if (from === null || from === undefined) from = to = el.value.length;
            if (from === to) { if (step < 0) from = Math.max(0, from - 1); else if (step > 0) to = Math.min(el.value.length, to + 1); }
            setValue(el, el.value.slice(0, from) + text + el.value.slice(to), ours(el));
            try { el.setSelectionRange(from + text.length, from + text.length); } catch (e) {}
        };
        const typing = editable(el) && !el.isContentEditable && !el.readOnly && !el.disabled;
        const go = fire(el, 'keydown', init);
        if (go && plain) {
            if (key === 'Enter' && el.localName === 'input') submit(el);
            else if (key === 'Enter' && el.localName !== 'textarea' && !el.isContentEditable && el.click) el.click();
            else if (key === 'Tab') { const all = focusables(), at = all.indexOf(el); const next = at < 0 ? all[act.shift ? all.length - 1 : 0] : all[(at + (act.shift ? all.length - 1 : 1)) % all.length]; if (next) next.focus(); }
            else if ((key === 'Backspace' || key === 'Delete') && typing) splice('', key === 'Delete' ? 1 : -1);
            else if ((key === 'Backspace' || key === 'Delete') && el.isContentEditable) document.execCommand(key === 'Delete' ? 'forwardDelete' : 'delete');
            else if (toggles) el.click();
            else if (ch && el.isContentEditable) document.execCommand('insertText', false, ch);
            else if (ch && typing) splice(ch, 0);
            else if (key === 'PageDown' || key === 'PageUp' || key === 'Space') scrollBy(0, (key === 'PageUp' || (key === 'Space' && act.shift) ? -1 : 1) * innerHeight * 0.9);
            else if ((key === 'Home' || key === 'End') && !editable(el)) scrollTo(scrollX, key === 'Home' ? 0 : document.documentElement.scrollHeight);
        }
        fire(el, 'keyup', init);
        return 'ok';
    }
    case 'hover': {
        el.scrollIntoView({ block: 'center', inline: 'center' });
        flash(el);
        const at = Object.assign({ isPrimary: true, pointerId: 1, pointerType: 'mouse', button: -1, buttons: 0 }, center(el));
        for (const type of ['pointerover', 'pointerenter', 'mouseover', 'mouseenter', 'pointermove', 'mousemove']) fire(el, type, Object.assign({ bubbles: !type.endsWith('enter') }, at));
        return 'ok';
    }
    case 'fill': {
        const toggle = f => f.localName === 'input' && /^(checkbox|radio)$/.test(f.type);
        const onOff = value => /^(true|on|yes|1|checked)$/i.test(value.trim()) ? true : /^(false|off|no|0|unchecked)$/i.test(value.trim()) ? false : null;
        const items = act.fields.map(([id, value]) => ({ id, value, f: st.map.get(id) && st.map.get(id).deref() }));
        for (const item of items) {
            const { id, value, f } = item;
            if (!f || !f.isConnected) return 'stale';
            if (sensitive(f) && st.password.has(f)) return 'refused:password';
            if (!(editable(f) || f.localName === 'select' || toggle(f)) || f.readOnly || f.disabled) return 'error:element ' + id + ' is not a field to fill';
            if (toggle(f) && onOff(value) === null) return 'error:element ' + id + ' takes true or false';
            if (f.localName !== 'select') continue;
            const want = value.trim().toLowerCase();
            item.option = [...f.options].find(o => o.value === value) || [...f.options].find(o => o.label.trim().toLowerCase() === want);
            if (!item.option) return 'error:element ' + id + ' has no such option';
        }
        if ((act.submit || items.some(({ f }) => !editable(f))) && guard(false)) return ask();
        let last = null;
        for (const { value, f, option } of items) {
            if (sensitive(f) && st.password.has(f)) return 'refused:password';
            flash(f);
            if (option) setValue(f, option.value, true);
            else if (toggle(f)) {
                const on = onOff(value);
                if (f.checked === on) continue;
                if (on || f.type === 'checkbox') f.click();
                else { f.checked = false; f.dispatchEvent(new Event('input', { bubbles: true, composed: true })); f.dispatchEvent(new Event('change', { bubbles: true })); }
            } else {
                f.focus();
                if (sensitive(f) && st.password.has(f)) return 'refused:password';
                if (f.isContentEditable) { document.execCommand('selectAll'); document.execCommand('insertText', false, value); }
                else setValue(f, value, true);
                if (f.form || f.closest('form')) last = f;
            }
        }
        if (!act.submit) return 'ok';
        if (!last) return 'error:no text field filled here is in a form to submit';
        last.focus();
        if (!confirmed && !trusted && (submits || filledSensitive())) { st.typed = new WeakRef(last); return 'confirm:typed'; }
        if (!submit(last)) { fire(last, 'keydown', { key: 'Enter', code: 'Enter' }); fire(last, 'keyup', { key: 'Enter', code: 'Enter' }); }
        return 'ok';
    }
    case 'upload': {
        if (el.localName !== 'input' || el.type !== 'file') return 'error:not a file field';
        if (el.matches(':disabled')) return 'error:the file field is disabled';
        if (guard(true)) return ask();
        const bytes = Uint8Array.from(atob(act.data), c => c.charCodeAt(0));
        const files = new DataTransfer();
        files.items.add(new File([bytes], act.name, { type: act.mime }));
        el.scrollIntoView({ block: 'center' });
        flash(el);
        el.files = files.files;
        el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        return 'ok';
    }
    case 'scroll': {
        if (target === 0) scrollBy(0, (act.down ? 1 : -1) * innerHeight * 0.8);
        else { el.scrollIntoView({ block: 'center' }); flash(el); }
        return 'ok:' + Math.round(scrollY) + ' of ' + Math.max(0, document.documentElement.scrollHeight - innerHeight);
    }
}
return 'error:unknown action'; };
const roots = [window, ...shadowRoots];
for (const root of roots) root.addEventListener('submit', catcher, true);
let out;
try { out = run(); } finally { for (const root of roots) root.removeEventListener('submit', catcher, true); }
if (caught && out.startsWith('ok')) { st.typed = new WeakRef(el); return act.kind === 'type' ? 'confirm:typed' : 'confirm'; }
return out;";

impl AgentScript<'_> {
    pub fn source(&self) -> String {
        match self {
            AgentScript::Snapshot { signed_in } => {
                format!("const MAX = {MAX_ELEMENTS}, signedIn = {signed_in};\nconst PIECE = {MAX_PIECE_CHARS};\n{COMMON}\n{SNAPSHOT}")
            }
            AgentScript::Look { signed_in, change, ms } => format!(
                "const MAX = {MAX_ELEMENTS}, signedIn = {signed_in}, change = {change};\nconst PIECE = {MAX_PIECE_CHARS}, MS = {ms}, QUIET = {QUIET_MS}, RESTLESS = {RESTLESS_MS};\n{COMMON}\n{LOOK}\n{}",
                SNAPSHOT.replacen("return lines", "return unloading + lines", 1)
            ),
            AgentScript::Act { target, act, confirmed, submits, trusted } => {
                let act = match act {
                    Act::Click => "{ kind: 'click' }".to_string(),
                    Act::Type { text, submit } => format!("{{ kind: 'type', text: {}, submit: {submit} }}", js_string(text)),
                    Act::Select(value) => format!("{{ kind: 'select', value: {} }}", js_string(value)),
                    Act::Key { key, ctrl, alt, shift, meta } => {
                        format!("{{ kind: 'key', key: {}, ctrl: {ctrl}, alt: {alt}, shift: {shift}, meta: {meta} }}", js_string(key))
                    }
                    Act::Hover => "{ kind: 'hover' }".to_string(),
                    Act::Fill { fields, submit } => {
                        let fields: Vec<String> = fields.iter().map(|(id, value)| format!("[{id}, {}]", js_string(value))).collect();
                        format!("{{ kind: 'fill', fields: [{}], submit: {submit} }}", fields.join(", "))
                    }
                    Act::Scroll { down } => format!("{{ kind: 'scroll', down: {down} }}"),
                    Act::Paste(text) => format!("{{ kind: 'paste', text: {} }}", js_string(text)),
                    Act::Submit => "{ kind: 'submit' }".to_string(),
                    Act::Point { x, y, to, width, doc } => {
                        let to = to.map_or("null".to_string(), |(x, y)| format!("[{x}, {y}]"));
                        format!("{{ kind: 'point', x: {x}, y: {y}, to: {to}, width: {}, doc: {} }}", width.max(&1), js_string(doc))
                    }
                    Act::Upload { name, mime, data } => {
                        format!("{{ kind: 'upload', name: {}, mime: {}, data: {} }}", js_string(name), js_string(mime), js_string(data))
                    }
                };
                format!("const target = {target}, confirmed = {confirmed}, submits = {submits}, trusted = {trusted}, act = {act};\n{COMMON}\n{ACT}")
            }
            AgentScript::Sensitive { signed_in } => format!(
                "const signedIn = {signed_in}, LIMIT = {MAX_SHOWN_CHARS};\n{COMMON}\n{SHOWN}\nreturn (filledSensitive(signedIn && userField) || (signedIn && foreignFrame()) ? '1:' : shown === null ? '2:' : '0:' + shown + '\\u0003') + st.doc + '|' + VIEW();"
            ),
            AgentScript::Wait { text } => format!(
                "const want = {};\nif (document.readyState !== 'complete') return '';\nif (!want) return '1';\nconst text = document.body ? document.body.innerText : '', at = text.indexOf(want);\nreturn at < 0 ? '' : '1' + text.slice(Math.max(0, at - 100000), at + 100000);",
                text.map_or("null".to_string(), js_string)
            ),
        }
    }
}

pub fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_text_stays_a_string_literal() {
        let hostile = "'; alert(1); //\"\n</script>\u{2028}";
        let typed = AgentScript::Act { target: 3, act: Act::Type { text: hostile, submit: false }, confirmed: false, submits: false, trusted: false }.source();
        assert!(typed.starts_with("const target = 3, confirmed = false, submits = false, trusted = false, act = { kind: 'type', text: \""));
        assert!(!typed.contains("'; alert(1)"));
        let wait = AgentScript::Wait { text: Some(hostile) }.source();
        assert!(!wait.contains("'; alert(1)"));
        assert!(AgentScript::Wait { text: None }.source().starts_with("const want = null;"));
        let upload = AgentScript::Act {
            target: 2,
            act: Act::Upload { name: hostile, mime: "text/plain", data: "QQ==" },
            confirmed: true,
            submits: false,
            trusted: false,
        }
        .source();
        assert!(upload.starts_with("const target = 2, confirmed = true, submits = false, trusted = false, act = { kind: 'upload', name: \""));
        assert!(!upload.contains("'; alert(1)"));
    }

    #[test]
    fn a_point_is_sent_as_numbers() {
        let drag = AgentScript::Act {
            target: 0,
            act: Act::Point { x: 10, y: 20, to: Some((30, 40)), width: 0, doc: "d" },
            confirmed: false,
            submits: true,
            trusted: false,
        }
        .source();
        assert!(drag.starts_with(
            "const target = 0, confirmed = false, submits = true, trusted = false, act = { kind: 'point', x: 10, y: 20, to: [30, 40], width: 1, doc: \"d\" };"
        ));
        let click =
            AgentScript::Act { target: 0, act: Act::Point { x: 1, y: 2, to: None, width: 1280, doc: "d" }, confirmed: false, submits: false, trusted: false }
                .source();
        assert!(click.contains("act = { kind: 'point', x: 1, y: 2, to: null, width: 1280, doc: \"d\" };"));
        assert!(click.contains("if (act.doc !== st.doc + '|' + VIEW()) return 'error:"), "a point holds only in the view of its screenshot");
        assert!(AgentScript::Sensitive { signed_in: false }.source().ends_with(" + st.doc + '|' + VIEW();"));
    }

    #[test]
    fn keys_fields_and_trust_are_sent_as_literals() {
        let key = AgentScript::Act {
            target: 0,
            act: Act::Key { key: "k", ctrl: true, alt: false, shift: true, meta: false },
            confirmed: false,
            submits: false,
            trusted: false,
        }
        .source();
        assert!(key.contains("act = { kind: 'key', key: \"k\", ctrl: true, alt: false, shift: true, meta: false };"));
        let fields = [(4, "a\"); alert(1); //".to_string()), (7, "true".to_string())];
        let fill = AgentScript::Act { target: 0, act: Act::Fill { fields: &fields, submit: true }, confirmed: false, submits: true, trusted: true }.source();
        assert!(fill.starts_with("const target = 0, confirmed = false, submits = true, trusted = true, act = { kind: 'fill', fields: [[4, \""));
        assert!(fill.contains(", [7, \"true\"]], submit: true };"));
        assert!(fill.contains(r#"fields: [[4, "a\"); alert(1); //"], "#), "field text stays a string literal");
        assert!(fill.contains("const guard = (submitting) => !confirmed && !trusted && "), "Allow All lifts the confirmations");
        assert!(fill.contains("if (sensitive(f) && st.password.has(f)) return 'refused:password';"), "Allow All still never types passwords");
    }

    #[test]
    fn the_snapshot_is_capped() {
        assert!(AgentScript::Snapshot { signed_in: false }.source().starts_with(&format!("const MAX = {MAX_ELEMENTS}, signedIn = false;")));
    }
}
