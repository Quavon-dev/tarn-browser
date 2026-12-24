// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// Body of callAsyncJavaScript in a dedicated WKContentWorld. Invoked by AppKit,
// never registered as a page listener. Never return field values to the app.
if (self !== top || !isSecureContext || self.origin !== origin || location.origin !== origin || location.protocol !== 'https:') return false;
// Walk only the active chain. A closed or overly deep tree is not eligible.
const focused = () => {
    let node = document.activeElement;
    for (let depth = 0; depth < 8 && node?.shadowRoot?.activeElement; depth++) {
        node = node.shadowRoot.activeElement;
    }
    return node;
};
const field = focused();
const visible = e => {
    if (!(e instanceof HTMLInputElement) || e.ownerDocument !== document || !e.isConnected ||
        e.matches(':disabled, [readonly]') || e.closest('[inert], [hidden], [aria-hidden=true]')) return false;
    const r = e.getBoundingClientRect();
    if (r.width < 18 || r.height < 10 || r.width > innerWidth * 1.1) return false;
    if (e.checkVisibility && !e.checkVisibility({opacityProperty:true, visibilityProperty:true})) return false;
    const x = r.left + r.width / 2, y = r.top + r.height / 2;
    let hit = document.elementFromPoint(x, y);
    for (let depth = 0; depth < 8 && hit && hit !== e; depth++) {
        if (!hit.shadowRoot || hit.closest('[inert], [hidden], [aria-hidden=true]')) return false;
        hit = hit.shadowRoot.elementFromPoint?.(x, y);
    }
    return hit === e;
};
if (!visible(field)) return false;
const form = field.form;
// Named controls can shadow form.action, method and elements even in an isolated world.
const formValue = key => Object.getOwnPropertyDescriptor(HTMLFormElement.prototype, key).get.call(form);
const safeForm = () => {
    if (!form) return true;
    try {
        const to = new URL(formValue('action'), document.baseURI);
        if (to.origin !== origin || to.protocol !== 'https:' || to.username || to.password) return false;
        // A submit button can override the default form destination.
        // form.elements leaves out image buttons.
        const images = Array.from(field.getRootNode().querySelectorAll('input')).filter(e => e.type === 'image' && e.form === form);
        const elements = [...formValue('elements'), ...images];
        if (elements.length > 64) return false;
        // A form that asks for GET would put a named password in the address, so in history and logs.
        // One that names no method is usually sent by the page's script.
        const hasNamedSecret = elements.some(e =>
            e instanceof HTMLInputElement && e.type === 'password' && e.name);
        if (hasNamedSecret && Element.prototype.hasAttribute.call(form, 'method') && formValue('method') !== 'post') return false;
        for (const control of elements) {
            if (hasNamedSecret && control.hasAttribute('formmethod') && control.formMethod !== 'post') return false;
            if (!control.hasAttribute('formaction')) continue;
            const target = new URL(control.formAction, document.baseURI);
            if (target.origin !== origin || target.username || target.password) return false;
        }
        return true;
    } catch { return false; }
};
if (!safeForm()) return false;
const auto = e => e.autocomplete.toLowerCase().split(/\s+/);
const login = e => e instanceof HTMLInputElement && ['text', 'email', 'tel'].includes(e.type) &&
    !auto(e).includes('one-time-code') && (e.type === 'email' || auto(e).some(v => ['email','username'].includes(v)) ||
    /^(user(name)?|email|identifier(id)?|login|loginid|user[_-]?(name|email)|e-mail|account)$/i.test(e.name || e.id));
const password = e => e instanceof HTMLInputElement && e.type === 'password' &&
    !auto(e).some(v => v === 'one-time-code' || v.startsWith('cc-')) && !/otp|pin.code|verification.code/i.test(e.name);
if (!login(field) && !password(field)) return false;
const isNew = e => auto(e).includes('new-password');
// Some sign-in cards use nested divs and a JS button instead of a form.
// Pair only a unique adjacent login and password in the same small card.
// Do not scan the document, join unrelated forms or cross a dialog boundary.
function controls() {
    if (form) return Array.from(formValue('elements'));
    const apart = e => e.form || e.closest('form, dialog, [role=dialog], [role=form]') !== field.closest('form, dialog, [role=dialog], [role=form]');
    let box = field.parentElement;
    for (let depth = 0; box && box !== document.body && depth < 5; depth++, box = box.parentElement) {
        const inputs = box.getElementsByTagName('input');
        if (inputs.length > 8) break;
        if (inputs.length > 1) {
            const pair = Array.from(inputs).filter(e => (login(e) || password(e)) && visible(e));
            if (pair.length > 1) {
                if (pair.some(apart)) break;
                // A sign-up card: a new password, its confirmation and at most one login.
                const secrets = pair.filter(password);
                if (secrets.length > 1 && secrets.every(isNew) && pair.length - secrets.length < 2) return pair;
                if (pair.length !== 2 || !login(pair[0]) || !password(pair[1])) break;
                const a = pair[0].getBoundingClientRect(), b = pair[1].getBoundingClientRect();
                if (b.top < a.bottom - 2 || b.top - a.bottom > 160 ||
                    Math.abs(a.left - b.left) > Math.min(a.width, b.width) / 3) break;
                return pair;
            }
        }
        if (box.matches('form, dialog, [role=dialog], [role=form]')) break;
    }
    return [field];
}
const candidates = controls();
const users = candidates.filter(e => login(e) && visible(e));
const secrets = candidates.filter(e => password(e) && visible(e));
const fresh = isNew(field) || (login(field) && secrets.some(isNew));
const user = login(field) ? field : (users.length === 1 ? users[0] : null);
const targets = fresh ? secrets.filter(isNew) : password(field) ? [field] : secrets.length === 1 ? secrets : [];
const r = field.getBoundingClientRect();
// A weak reference to a JS wrapper can disappear during the biometric
// prompt. Tag the exact nodes in this isolated world only. No DOM attributes,
// retained form objects, page-readable tokens, or saved values.
const mark = Symbol.for('tarn.local-password-field');
const identity = e => e ? (e[mark] ??= Symbol()) : null;
if (operation === 'inspect') {
    globalThis.tarnFields = {nonce, field:identity(field), form:identity(form), user:identity(user),
        targets:targets.map(identity), fresh, href:location.href, x:r.x, y:r.y};
    return {x:r.x, y:r.y, w:r.width, h:r.height, width:innerWidth, height:innerHeight, fresh, hasPassword:targets.length > 0};
}
const previous = globalThis.tarnFields;
delete globalThis.tarnFields;
if (!previous || previous.nonce !== nonce || previous.field !== identity(field) ||
    previous.form !== identity(form) || previous.user !== identity(user) ||
    previous.targets.length !== targets.length || targets.some((e, i) => previous.targets[i] !== identity(e)) ||
    previous.href !== location.href || previous.fresh !== fresh || Math.abs(previous.x-r.x) > 3 ||
    Math.abs(previous.y-r.y) > 3 || (fresh && operation !== 'new')) return false;
const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
const put = (e,value) => {
    set.call(e,value);
    e.dispatchEvent(new InputEvent('input',{bubbles:true, composed:true, inputType:'insertReplacementText'}));
    e.dispatchEvent(new Event('change',{bubbles:true}));
};
if (user && username && user.value !== username) put(user,username);
if (!targets.length) return !!user && !!username;
// Checked before each field, since the page's own listeners run in between.
for (const pass of targets) {
    if (!password(pass) || !visible(pass) || pass.form !== form || !safeForm() ||
        (!form && (!controls().includes(pass) || (user && (!visible(user) || user.form)))) ||
        focused() !== field || field.form !== form || pass.getRootNode() !== field.getRootNode() ||
        !visible(field) || location.href !== previous.href || !secret ||
        (isNew(pass) && operation !== 'new')) return false;
    put(pass,secret);
}
return true;
