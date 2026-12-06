// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// Adapted from GPUI's `examples/input.rs` (Zed Industries, Apache-2.0).

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, size,
};

use engine::menu::Item;

use crate::theme::Theme;
use unicode_segmentation::*;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        DeleteToBeginning,
        DeleteToEnd,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectToBeginning,
        SelectToEnd,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Submit,
        Cancel,
        Up,
        Down,
        Undo,
        Redo,
    ]
);

pub enum TextInputEvent {
    Changed,
    Submit,
    Cancel,
    Up,
    Down,
    /// Right was pressed with the caret at the end and nothing selected.
    PastEnd,
    /// The context menu closed; a pop-up that closes on losing activation checks it again here.
    MenuClosed,
}

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("TextInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("secondary-a", SelectAll, ctx),
        KeyBinding::new("secondary-v", Paste, ctx),
        KeyBinding::new("secondary-c", Copy, ctx),
        KeyBinding::new("secondary-x", Cut, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectToBeginning, ctx),
        KeyBinding::new("shift-end", SelectToEnd, ctx),
        KeyBinding::new("cmd-left", Home, ctx),
        KeyBinding::new("cmd-right", End, ctx),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, ctx),
        KeyBinding::new("enter", Submit, ctx),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("secondary-z", Undo, ctx),
        KeyBinding::new("secondary-shift-z", Redo, ctx),
    ]);
    cx.bind_keys(editing_keys(ctx));
}

/// The system's own text editing keys: ⌘ for line ends, ⌥ for words and the Emacs keys.
#[cfg(target_os = "macos")]
fn editing_keys(ctx: Option<&str>) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("shift-cmd-left", SelectToBeginning, ctx),
        KeyBinding::new("shift-cmd-right", SelectToEnd, ctx),
        KeyBinding::new("cmd-backspace", DeleteToBeginning, ctx),
        KeyBinding::new("cmd-delete", DeleteToEnd, ctx),
        KeyBinding::new("alt-left", WordLeft, ctx),
        KeyBinding::new("alt-right", WordRight, ctx),
        KeyBinding::new("alt-shift-left", SelectWordLeft, ctx),
        KeyBinding::new("alt-shift-right", SelectWordRight, ctx),
        KeyBinding::new("alt-backspace", DeleteWordLeft, ctx),
        KeyBinding::new("alt-delete", DeleteWordRight, ctx),
        KeyBinding::new("ctrl-a", Home, ctx),
        KeyBinding::new("ctrl-e", End, ctx),
        KeyBinding::new("ctrl-k", DeleteToEnd, ctx),
    ]
}

/// The system's own text editing keys: Ctrl for words.
#[cfg(not(target_os = "macos"))]
fn editing_keys(ctx: Option<&str>) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("secondary-left", WordLeft, ctx),
        KeyBinding::new("secondary-right", WordRight, ctx),
        KeyBinding::new("secondary-shift-left", SelectWordLeft, ctx),
        KeyBinding::new("secondary-shift-right", SelectWordRight, ctx),
        KeyBinding::new("secondary-backspace", DeleteWordLeft, ctx),
        KeyBinding::new("secondary-delete", DeleteWordRight, ctx),
    ]
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<Shaped>,
    last_bounds: Option<Bounds<Pixels>>,
    mirror_layout: Option<Shaped>,
    mirror_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    masked: bool,
    multi_line: bool,
    inserted: bool,
    paste_and_go: bool,
    /// Context menus open; a second can open before the first has closed.
    menu_open: usize,
    scroll: Pixels,
    mirror_scroll: Pixels,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where the caret stood after the last typed text, so typing on from there joins its undo step.
    typing_at: Option<usize>,
    /// Where an inline completion appended by `append_selected` starts.
    completion: Option<usize>,
}

/// The text and selection before an edit, for Undo and Redo.
type Snapshot = (SharedString, Range<usize>);

const MAX_UNDO: usize = 100;
/// The rows a multi-line field shows while it holds fewer.
const MIN_ROWS: usize = 3;
const BULLET: char = '•';

/// An entry of a field's context menu.
#[derive(Clone, Copy)]
enum Edit {
    Cut,
    Copy,
    Paste,
    PasteAndGo,
    SelectAll,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        TextInput {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            mirror_layout: None,
            mirror_bounds: None,
            is_selecting: false,
            masked: false,
            multi_line: false,
            inserted: false,
            paste_and_go: false,
            menu_open: 0,
            scroll: Pixels::ZERO,
            mirror_scroll: Pixels::ZERO,
            undo: Vec::new(),
            redo: Vec::new(),
            typing_at: None,
            completion: None,
        }
    }

    /// Offers Paste and Go in the field's context menu, for the address field.
    pub fn with_paste_and_go(mut self) -> Self {
        self.paste_and_go = true;
        self
    }

    /// Replaces the content with the clipboard's text and submits it, as pasting and pressing
    /// Enter would.
    pub fn paste_and_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An IME composition would otherwise be the range the paste replaces.
        self.marked_range = None;
        self.selected_range = 0..self.content.len();
        self.paste(&Paste, window, cx);
        cx.emit(TextInputEvent::Submit);
    }

    /// Shows bullets instead of the text, for passwords.
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    /// Takes several lines: Enter starts a new one, and Up and Down move between them.
    pub fn multi_line(mut self) -> Self {
        self.multi_line = true;
        self
    }

    pub fn tab_stop(mut self) -> Self {
        self.focus_handle = self.focus_handle.tab_stop(true);
        self
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replaces the content and selects all of it.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.reset();
        self.content = text.into();
        self.selected_range = 0..self.content.len();
        cx.notify();
    }

    /// Selects all of the content with the caret at its start, so a long text shows from its beginning.
    pub fn select_all_from_start(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = true;
        cx.notify();
    }

    /// Whether the last edit typed text rather than removing or pasting it.
    pub fn inserted(&self) -> bool {
        self.inserted
    }

    /// Whether the caret sits at the end with nothing selected and no IME composition open.
    pub fn caret_at_end(&self) -> bool {
        self.marked_range.is_none() && self.selected_range == (self.content.len()..self.content.len())
    }

    /// Appends `suffix` selected, so typing replaces it and Backspace removes it.
    pub fn append_selected(&mut self, suffix: &str, cx: &mut Context<Self>) {
        let start = self.content.len();
        self.content = format!("{}{suffix}", self.content).into();
        self.selected_range = start..self.content.len();
        self.selection_reversed = false;
        self.completion = Some(start);
        cx.notify();
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.multi_line {
            self.typing_at = None;
            return self.replace_text_in_range(None, "\n", window, cx);
        }
        cx.emit(TextInputEvent::Submit);
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextInputEvent::Cancel);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if !self.move_row(false, cx) {
            cx.emit(TextInputEvent::Up);
        }
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if !self.move_row(true, cx) {
            cx.emit(TextInputEvent::Down);
        }
    }

    /// Moves the caret to the row above or below at the same x, in a multi-line field.
    fn move_row(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(shaped) = self.last_layout.as_ref().filter(|s| self.multi_line && s.text == self.display_text()) else { return false };
        let (row, x) = shaped.x_for(self.cursor_offset());
        let Some(row) = (if down { row.checked_add(1) } else { row.checked_sub(1) }).filter(|r| *r < shaped.lines.len()) else { return false };
        let at = shaped.index_at(row, x);
        self.move_to(at, cx);
        true
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.undo.pop() {
            let current = self.restore(snapshot, cx);
            self.redo.push(current);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.redo.pop() {
            let current = self.restore(snapshot, cx);
            self.undo.push(current);
        }
    }

    /// Puts back `snapshot`'s text and selection and returns what it replaced.
    fn restore(&mut self, (content, selection): Snapshot, cx: &mut Context<Self>) -> Snapshot {
        let current = (std::mem::replace(&mut self.content, content), self.selected_range.clone());
        self.selected_range = selection;
        self.selection_reversed = false;
        self.marked_range = None;
        self.typing_at = None;
        self.inserted = false;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
        current
    }

    /// Keeps the text before an edit for Undo, unless the edit types on where the last one ended.
    /// An inline completion the edit replaces is not part of that text, so deleting only the
    /// completion leaves the text as it was and keeps no step.
    fn record(&mut self, typing: bool, range: &Range<usize>) {
        let completion = shown_completion(self.completion.take(), &self.selected_range, range, self.content.len());
        let (start, snapshot) = match completion {
            Some(at) => (at, (self.content[..at].to_owned().into(), at..at)),
            None => (range.start, (self.content.clone(), self.selected_range.clone())),
        };
        let merges = typing && (range.is_empty() || completion.is_some()) && self.typing_at == Some(start);
        if !merges && !(completion.is_some() && !typing) {
            if self.undo.len() == MAX_UNDO {
                self.undo.remove(0);
            }
            self.undo.push(snapshot);
        }
        self.redo.clear();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.caret_at_end() {
            cx.emit(TextInputEvent::PastEnd);
        } else if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(word_left(&self.content, self.selected_range.start), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(word_right(&self.content, self.selected_range.end), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(word_left(&self.content, self.cursor_offset()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(word_right(&self.content, self.cursor_offset()), cx);
    }

    fn select_to_beginning(&mut self, _: &SelectToBeginning, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, cx);
    }

    fn select_to_end(&mut self, _: &SelectToEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(word_left(&self.content, self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(word_right(&self.content, self.cursor_offset()), cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete_to_beginning(&mut self, _: &DeleteToBeginning, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_through(0, window, cx)
    }

    fn delete_to_end(&mut self, _: &DeleteToEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_through(self.content.len(), window, cx)
    }

    /// Deletes the selection together with everything between it and `offset`.
    fn delete_through(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = extend(&self.selected_range, offset);
        self.selection_reversed = false;
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let at = self.index_for_mouse_position(event.position);
        self.press(at, event.modifiers.shift, event.click_count, cx);
    }

    /// A press at `at`: moves the caret, extends the selection with Shift, selects the word on a
    /// double click and everything on a triple click or a double click in a masked field.
    fn press(&mut self, at: usize, shift: bool, clicks: usize, cx: &mut Context<Self>) {
        self.is_selecting = clicks < 2;
        let (from, to) = match clicks {
            _ if shift => return self.select_to(at, cx),
            0 | 1 => (at, at),
            2 if !self.masked => {
                let word = word_at(&self.content, at);
                (word.start, word.end)
            }
            _ => (0, self.content.len()),
        };
        self.selection_reversed = false;
        self.selected_range = from..to;
        cx.notify();
    }

    /// Cut, Copy, Paste and Select All, by mouse. The menu runs the system's modal tracking
    /// loop, so it opens from a task, outside this update.
    fn on_right_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.focus(&self.focus_handle);
        let at = self.index_for_mouse_position(event.position);
        self.show_menu(at, window, cx);
    }

    pub fn mirror_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.index_in(self.mirror_bounds.as_ref(), self.mirror_layout.as_ref(), self.mirror_scroll, position);
        self.show_menu(at, window, cx);
    }

    fn show_menu(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !(self.selected_range.start..=self.selected_range.end).contains(&at) {
            self.move_to(at, cx);
        }
        let Some(host) = engine::Host::from_window(window) else { return };
        let selected = !self.selected_range.is_empty() && !self.masked;
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text()).is_some_and(|t| !t.trim().is_empty());
        let mut items = vec![
            Item::action("Cut", Edit::Cut).enabled(selected),
            Item::action("Copy", Edit::Copy).enabled(selected),
            Item::action("Paste", Edit::Paste).enabled(clipboard),
        ];
        if self.paste_and_go {
            items.push(Item::action("Paste and Go", Edit::PasteAndGo).enabled(clipboard));
        }
        items.extend([Item::Separator, Item::action("Select All", Edit::SelectAll).enabled(!self.content.is_empty())]);
        self.menu_open += 1;
        cx.spawn_in(window, async move |this, cx| {
            let chosen = crate::menu::show(&host, items, None, false, cx).await;
            this.update_in(cx, |this, window, cx| {
                this.menu_open = this.menu_open.saturating_sub(1);
                if this.menu_open == 0 {
                    cx.emit(TextInputEvent::MenuClosed);
                }
                match chosen {
                    Some(Edit::Cut) => this.cut(&Cut, window, cx),
                    Some(Edit::Copy) => this.copy(&Copy, window, cx),
                    Some(Edit::Paste) => this.paste(&Paste, window, cx),
                    Some(Edit::PasteAndGo) => this.paste_and_go(window, cx),
                    Some(Edit::SelectAll) => this.select_all(&SelectAll, window, cx),
                    None => {}
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the field's context menu is open: macOS's menu takes the window's activation,
    /// so a pop-up that closes when it loses activation must stay open meanwhile.
    pub fn menu_open(&self) -> bool {
        self.menu_open > 0
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn show_character_palette(&mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let multi_line = self.multi_line;
            let line: String = text.replace("\r\n", "\n").chars().map(|c| if c.is_control() && !(multi_line && c == '\n') { ' ' } else { c }).collect();
            self.typing_at = None;
            self.replace_text_in_range(None, &line, window, cx);
            self.typing_at = None;
            self.inserted = false;
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(self.content[self.selected_range.clone()].to_string()));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed { self.selected_range.start } else { self.selected_range.end }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        self.index_in(self.last_bounds.as_ref(), self.last_layout.as_ref(), self.scroll, position)
    }

    pub fn mirror_press(&mut self, position: Point<Pixels>, shift: bool, clicks: usize, cx: &mut Context<Self>) {
        let at = self.index_in(self.mirror_bounds.as_ref(), self.mirror_layout.as_ref(), self.mirror_scroll, position);
        self.press(at, shift, clicks, cx);
    }

    pub fn mirror_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_in(self.mirror_bounds.as_ref(), self.mirror_layout.as_ref(), self.mirror_scroll, position), cx);
        }
    }

    pub fn mirror_release(&mut self) {
        self.is_selecting = false;
    }

    fn index_in(&self, bounds: Option<&Bounds<Pixels>>, shaped: Option<&Shaped>, scroll: Pixels, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(shaped)) = (bounds, shaped) else {
            return 0;
        };
        if shaped.text != self.display_text() {
            return self.content.len();
        }
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let row = (((position.y - bounds.top()) / shaped.line_height) as usize).min(shaped.lines.len() - 1);
        let shown = shaped.index_at(row, position.x - bounds.left() + scroll);
        if !self.masked {
            return shown;
        }
        self.content.char_indices().nth(shown / BULLET.len_utf8()).map_or(self.content.len(), |(ix, _)| ix)
    }

    /// The text as drawn: the content, or a bullet per character when masked.
    fn display_text(&self) -> SharedString {
        if self.masked { BULLET.to_string().repeat(self.content.chars().count()).into() } else { self.content.clone() }
    }

    /// `offset` in the content as an offset in `display_text`.
    fn display_offset(&self, offset: usize) -> usize {
        if self.masked { self.content[..offset].chars().count() * BULLET.len_utf8() } else { offset }
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        from_utf16(&self.content, offset)
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).rev().find_map(|(idx, _)| (idx < offset).then_some(idx)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content.grapheme_indices(true).find_map(|(idx, _)| (idx > offset).then_some(idx)).unwrap_or(self.content.len())
    }

    pub fn reset(&mut self) {
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
        self.is_selecting = false;
        self.inserted = false;
        self.scroll = Pixels::ZERO;
        self.mirror_scroll = Pixels::ZERO;
        self.undo.clear();
        self.redo.clear();
        self.typing_at = None;
        self.completion = None;
    }
}

/// Where the inline completion an edit of `range` replaces starts: the completion appended at
/// `completion` is still the selection, up to the end of the text.
fn shown_completion(completion: Option<usize>, selected: &Range<usize>, range: &Range<usize>, len: usize) -> Option<usize> {
    completion.filter(|at| *selected == (*at..len) && range == selected && *at < len)
}

/// The UTF-8 offset in `text` of the UTF-16 `offset`, clamped to its end.
fn from_utf16(text: &str, offset: usize) -> usize {
    let mut utf8_offset = 0;
    let mut utf16_count = 0;
    for ch in text.chars() {
        if utf16_count >= offset {
            break;
        }
        utf16_count += ch.len_utf16();
        utf8_offset += ch.len_utf8();
    }
    utf8_offset
}

/// The selection an IME asks for while composing: `selected_utf16` counts in `new_text`, which
/// now starts at `start`.
fn composing_selection(start: usize, new_text: &str, selected_utf16: &Range<usize>) -> Range<usize> {
    start + from_utf16(new_text, selected_utf16.start)..start + from_utf16(new_text, selected_utf16.end)
}

/// The word, run of spaces or punctuation mark at `offset`, for a double click; at the end, the
/// last one.
fn word_at(text: &str, offset: usize) -> Range<usize> {
    let mut segments = text.split_word_bound_indices().map(|(ix, segment)| ix..ix + segment.len());
    segments.clone().find(|range| range.contains(&offset)).or_else(|| segments.next_back()).unwrap_or(0..0)
}

/// The scroll that keeps the caret at `caret` (from the line's start) inside `width`, moving no
/// further than needed from `scroll` and leaving no blank space after the line's end.
fn scroll_to_caret(scroll: Pixels, caret: Pixels, line_width: Pixels, width: Pixels) -> Pixels {
    let caret_width = px(2.);
    let scroll = if caret < scroll {
        caret
    } else if caret + caret_width > scroll + width {
        caret + caret_width - width
    } else {
        scroll
    };
    scroll.min((line_width + caret_width - width).max(Pixels::ZERO)).max(Pixels::ZERO)
}

/// `range` grown to reach `offset`, so an inline completion is removed along with the typed text.
fn extend(range: &Range<usize>, offset: usize) -> Range<usize> {
    range.start.min(offset)..range.end.max(offset)
}

fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// The start of the word before `offset`, past any spaces or punctuation in between.
fn word_left(text: &str, offset: usize) -> usize {
    text[..offset].split_word_bound_indices().rev().find(|(_, segment)| is_word(segment)).map_or(0, |(ix, _)| ix)
}

/// The end of the word after `offset`, past any spaces or punctuation in between.
fn word_right(text: &str, offset: usize) -> usize {
    text[offset..].split_word_bound_indices().find(|(_, segment)| is_word(segment)).map_or(text.len(), |(ix, segment)| offset + ix + segment.len())
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        if self.masked {
            return Some("•".repeat(self.content[range].chars().count()));
        }
        Some(self.content[range].to_string())
    }

    fn selected_text_range(&mut self, _ignore_disabled_input: bool, _window: &mut Window, _cx: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected_range), reversed: self.selection_reversed })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range =
            range_utf16.as_ref().map(|range_utf16| self.range_from_utf16(range_utf16)).or(self.marked_range.clone()).unwrap_or(self.selected_range.clone());

        let typing = !new_text.is_empty();
        if self.marked_range.is_none() {
            self.record(typing, &range);
        }
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.marked_range.take();
        self.inserted = typing;
        self.typing_at = typing.then_some(self.selected_range.end);
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.masked {
            return self.replace_text_in_range(range_utf16, new_text, _window, cx);
        }
        let range =
            range_utf16.as_ref().map(|range_utf16| self.range_from_utf16(range_utf16)).or(self.marked_range.clone()).unwrap_or(self.selected_range.clone());

        if self.marked_range.is_none() {
            self.record(false, &range);
        }
        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|selected| composing_selection(range.start, new_text, selected))
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());

        cx.notify();
    }

    fn bounds_for_range(&mut self, range_utf16: Range<usize>, bounds: Bounds<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let shaped = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let at = |offset: usize| {
            let (row, x) = shaped.x_for(self.display_offset(offset));
            point(bounds.left() + x - self.scroll, bounds.top() + shaped.line_height * row as f32)
        };
        let (start, end) = (at(range.start), at(range.end));
        Some(Bounds::from_corners(start, point(end.x, end.y + shaped.line_height)))
    }

    fn character_index_for_point(&mut self, point: gpui::Point<Pixels>, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let shaped = self.last_layout.as_ref()?;

        if shaped.text != self.content {
            return None;
        }
        let row = ((line_point.y / shaped.line_height) as usize).min(shaped.lines.len() - 1);
        let utf8_index = shaped.start(row) + shaped.lines[row].index_for_x(line_point.x + self.scroll)?;
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
    mirror: bool,
}

/// The text as drawn, one shaped line per row.
struct Shaped {
    text: SharedString,
    lines: Vec<ShapedLine>,
    line_height: Pixels,
}

impl Shaped {
    /// Where row `row` starts in the drawn text.
    fn start(&self, row: usize) -> usize {
        self.lines[..row].iter().map(|line| line.text.len() + 1).sum()
    }

    /// The row holding the drawn offset `offset`, and its x in that row.
    fn x_for(&self, offset: usize) -> (usize, Pixels) {
        let row = row_of(self.lines.iter().map(|line| line.text.len()), offset);
        (row, self.lines[row].x_for_index(offset - self.start(row)))
    }

    /// The drawn offset closest to `x` in row `row`.
    fn index_at(&self, row: usize, x: Pixels) -> usize {
        self.start(row) + self.lines[row].closest_index_for_x(x)
    }

    fn width(&self) -> Pixels {
        self.lines.iter().map(|line| line.width).fold(Pixels::ZERO, Pixels::max)
    }
}

/// The row, of rows `lens` long and joined by one newline each, that holds `offset`.
fn row_of(lens: impl Iterator<Item = usize>, offset: usize) -> usize {
    let mut start = 0;
    let mut last = 0;
    for (row, len) in lens.enumerate() {
        last = row;
        if offset <= start + len {
            return row;
        }
        start += len + 1;
    }
    last
}

/// The part of `runs` that styles `range` of their text.
fn runs_in(runs: &[TextRun], range: Range<usize>) -> Vec<TextRun> {
    let mut at = 0;
    let mut cut: Vec<TextRun> = runs
        .iter()
        .filter_map(|run| {
            let (start, end) = (at.max(range.start), (at + run.len).min(range.end));
            at += run.len;
            (start < end).then(|| TextRun { len: end - start, ..run.clone() })
        })
        .collect();
    if cut.is_empty() {
        cut.extend(runs.first().map(|run| TextRun { len: 0, ..run.clone() }));
    }
    cut
}

pub fn mirror(input: Entity<TextInput>) -> impl IntoElement {
    let (press, menu, drag, release, outside) = (input.clone(), input.clone(), input.clone(), input.clone(), input.clone());
    div()
        .w_full()
        .overflow_hidden()
        .line_height(px(22.))
        .text_color(Theme::text())
        .cursor(CursorStyle::IBeam)
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, cx| {
            press.update(cx, |i, cx| i.mirror_press(e.position, e.modifiers.shift, e.click_count, cx))
        })
        .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            menu.update(cx, |i, cx| i.mirror_menu(e.position, window, cx))
        })
        .on_mouse_move(move |e: &MouseMoveEvent, _, cx| drag.update(cx, |i, cx| i.mirror_drag(e.position, cx)))
        .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, _, cx| release.update(cx, |i, _| i.mirror_release()))
        .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, _, cx| outside.update(cx, |i, _| i.mirror_release()))
        .child(TextElement { input, mirror: true })
}

struct PrepaintState {
    line: Option<Shaped>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    scroll: Pixels,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let input = self.input.read(cx);
        let rows = if input.content.is_empty() { 1 } else { input.content.split('\n').count() };
        let rows = if input.multi_line { rows.max(MIN_ROWS) } else { rows };
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = (window.line_height() * rows as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let style = window.text_style();
        let masked = input.masked;
        let active = self.mirror || input.focus_handle.is_focused(window);
        let (cursor, selected_range) =
            (input.display_offset(input.cursor_offset()), input.display_offset(input.selected_range.start)..input.display_offset(input.selected_range.end));

        let (display_text, text_color) =
            if input.content.is_empty() { (input.placeholder.clone(), Theme::faint().into()) } else { (input.display_text(), style.color) };

        let run = TextRun { len: display_text.len(), font: style.font(), color: text_color, background_color: None, underline: None, strikethrough: None };
        let runs = if let Some(marked_range) = input.marked_range.as_ref().filter(|_| !masked) {
            vec![
                TextRun { len: marked_range.start, ..run.clone() },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle { color: Some(run.color), thickness: px(1.0), wavy: false }),
                    ..run.clone()
                },
                TextRun { len: display_text.len() - marked_range.end, ..run },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let mut start = 0;
        let lines = display_text
            .split('\n')
            .map(|text| {
                let range = start..start + text.len();
                start = range.end + 1;
                window.text_system().shape_line(SharedString::from(text.to_owned()), font_size, &runs_in(&runs, range), None)
            })
            .collect();
        let line_height = window.line_height();
        let shaped = Shaped { text: display_text, lines, line_height };

        let (cursor_row, cursor_pos) = shaped.x_for(cursor);
        let scroll = if !active {
            Pixels::ZERO
        } else {
            scroll_to_caret(if self.mirror { input.mirror_scroll } else { input.scroll }, cursor_pos, shaped.width(), bounds.size.width)
        };
        let left = bounds.left() - scroll;
        let top = |row: usize| bounds.top() + line_height * row as f32;
        let (selection, cursor) = if selected_range.is_empty() {
            (Vec::new(), Some(fill(Bounds::new(point(left + cursor_pos, top(cursor_row)), size(px(2.), line_height)), Theme::accent_text())))
        } else {
            let ((first, from), (last, to)) = (shaped.x_for(selected_range.start), shaped.x_for(selected_range.end));
            let selection = (first..=last)
                .map(|row| {
                    let from = if row == first { from } else { Pixels::ZERO };
                    let to = if row == last { to } else { shaped.lines[row].width + px(4.) };
                    fill(Bounds::from_corners(point(left + from, top(row)), point(left + to, top(row) + line_height)), Theme::accent_soft())
                })
                .filter(|_| active)
                .collect();
            (selection, None)
        };
        PrepaintState { line: Some(shaped), cursor, selection, scroll }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        if !self.mirror {
            window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);
        }
        for selection in prepaint.selection.drain(..) {
            window.paint_quad(selection)
        }
        let Some(line) = prepaint.line.take() else {
            return;
        };
        let scroll = prepaint.scroll;
        for (row, shaped) in line.lines.iter().enumerate() {
            shaped.paint(point(bounds.left() - scroll, bounds.top() + line.line_height * row as f32), line.line_height, window, cx).ok();
        }

        if (self.mirror || focus_handle.is_focused(window))
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
        if self.mirror {
            self.input.update(cx, |input, _cx| {
                input.mirror_layout = Some(line);
                input.mirror_bounds = Some(bounds);
                input.mirror_scroll = scroll;
            });
            return;
        }
        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
            input.scroll = scroll;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_to_beginning))
            .on_action(cx.listener(Self::delete_to_end))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_to_beginning))
            .on_action(cx.listener(Self::select_to_end))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .overflow_hidden()
            .line_height(px(22.))
            .text_color(Theme::text())
            .child(TextElement { input: cx.entity(), mirror: false })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{composing_selection, extend, row_of, scroll_to_caret, shown_completion, word_at, word_left, word_right};
    use gpui::px;

    #[test]
    fn an_offset_belongs_to_the_row_it_ends_or_starts() {
        let rows = || "Best,\n\nAda".split('\n').map(str::len);
        assert_eq!(row_of(rows(), 0), 0);
        assert_eq!(row_of(rows(), 5), 0, "the end of a row, before its newline");
        assert_eq!(row_of(rows(), 6), 1, "an empty row");
        assert_eq!(row_of(rows(), 7), 2);
        assert_eq!(row_of(rows(), 10), 2);
        assert_eq!(row_of("one line".split('\n').map(str::len), 99), 0, "past the end, the last row");
    }

    #[test]
    fn a_composing_selection_counts_from_the_start_of_the_new_text() {
        let text = "日本😀";
        assert_eq!(composing_selection(5, text, &(2..2)), 11..11, "two UTF-16 units into the text, past 日本");
        assert_eq!(composing_selection(5, text, &(0..4)), 5..5 + text.len(), "the emoji is two UTF-16 units");
        assert_eq!(composing_selection(0, "ab", &(9..9)), 2..2, "a selection past the text stays inside it");
    }

    #[test]
    fn a_double_click_takes_the_word_under_it() {
        let text = "find gpui-docs";
        assert_eq!(word_at(text, 1), 0..4);
        assert_eq!(word_at(text, 4), 4..5, "a space selects the space");
        assert_eq!(word_at(text, 6), 5..9);
        assert_eq!(word_at(text, text.len()), 10..14, "past the end, the last word");
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn the_scroll_keeps_the_caret_in_view() {
        let (line, width) = (px(300.), px(100.));
        assert_eq!(scroll_to_caret(px(0.), px(50.), line, width), px(0.), "a caret in view moves nothing");
        assert_eq!(scroll_to_caret(px(0.), px(250.), line, width), px(152.), "a caret past the right edge pulls the text left");
        assert_eq!(scroll_to_caret(px(152.), px(20.), line, width), px(20.), "a caret before the left edge pulls it back");
        assert_eq!(scroll_to_caret(px(200.), px(200.), px(120.), width), px(22.), "no blank space after a line that shrank");
        assert_eq!(scroll_to_caret(px(30.), px(10.), px(60.), width), px(0.), "a line that fits is not scrolled");
    }

    #[test]
    fn delete_to_beginning_takes_everything_before_the_caret() {
        assert_eq!(extend(&(5..5), 0), 0..5);
    }

    #[test]
    fn delete_to_beginning_takes_a_selected_completion_too() {
        assert_eq!(extend(&(3..11), 0), 0..11);
    }

    #[test]
    fn an_edit_over_a_shown_completion_leaves_it_out_of_undo() {
        assert_eq!(shown_completion(Some(3), &(3..12), &(3..12), 12), Some(3), "typing over the completion");
        assert_eq!(shown_completion(Some(3), &(12..12), &(12..12), 12), None, "accepted with the caret at the end");
        assert_eq!(shown_completion(Some(3), &(3..12), &(3..12), 13), None, "the text changed since");
        assert_eq!(shown_completion(None, &(3..12), &(3..12), 12), None);
    }

    #[test]
    fn delete_to_end_takes_everything_after_the_selection() {
        assert_eq!(extend(&(2..4), 9), 2..9);
    }

    #[test]
    fn word_left_stops_at_the_start_of_each_word() {
        let url = "https://example.com/some-path";
        assert_eq!(word_left(url, url.len()), 25);
        assert_eq!(word_left(url, 25), 20);
        assert_eq!(word_left(url, 20), 8, "a host is one word");
        assert_eq!(word_left(url, 8), 0);
        assert_eq!(word_left(url, 3), 0);
        assert_eq!(word_left(url, 0), 0);
    }

    #[test]
    fn word_right_stops_at_the_end_of_each_word() {
        let query = "  rust   gpui ";
        assert_eq!(word_right(query, 0), 6);
        assert_eq!(word_right(query, 6), 13);
        assert_eq!(word_right(query, 13), query.len());
    }

    #[test]
    fn words_hold_non_latin_letters() {
        let text = "grüße Αθήνα";
        assert_eq!(word_left(text, text.len()), "grüße ".len());
        assert_eq!(word_right(text, 0), "grüße".len());
    }
}
