// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{
    browser::Browser,
    prefs::Pref,
    sidebar::{DraggedBookmark, site_icon},
};
use browser_core::bookmark_html;
use gpui::Focusable;
use gpui::{Entity, MouseButton, Subscription, Window, div, prelude::*, px};
use store::Id;
use ui::{
    controls::{button, field},
    icon::{Icon, icon},
    text::OneLine,
    text_input::{TextInput, TextInputEvent},
    theme::Theme,
};

pub(crate) struct Manager {
    profile: (bool, Id),
    folder: Option<Id>,
    selected: Vec<Id>,
    query: Entity<TextInput>,
    _events: Subscription,
    moving: bool,
}
fn legacy(marks: &[store::Bookmark]) -> Vec<Id> {
    marks
        .iter()
        .filter(|m| {
            m.url.is_none()
                && bookmark_html::toolbar(&m.title)
                && m.parent_id.is_none_or(|p| marks.iter().any(|r| r.id == p && r.parent_id.is_none() && r.title.starts_with("Imported from ")))
        })
        .map(|m| m.id)
        .collect()
}
impl Browser {
    pub(crate) fn manage_marks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.model.profile() else { return };
        self.close_bar(cx);
        self.close_command(w, cx);
        self.reload_bookmarks(cx);
        let query = cx.new(|cx| TextInput::new("Pesquisar favoritos", cx).tab_stop());
        let events = cx.subscribe_in(&query, w, |b, _, ev, w, cx| match ev {
            TextInputEvent::Changed => {
                if let Some(m) = &mut b.manager {
                    m.selected.clear();
                    m.moving = false;
                }
                cx.notify();
            }
            TextInputEvent::Cancel => b.close_command(w, cx),
            _ => {}
        });
        self.manager = Some(Manager { profile, folder: None, selected: vec![], query, _events: events, moving: false });
        for view in self.views.values() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        w.focus(&self.focus);
        cx.notify();
    }
    pub(crate) fn import_html(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((false, profile)) = self.model.profile() else {
            self.show_toast("Abra um perfil normal para importar.", None, cx);
            return;
        };
        self.close_bar(cx);
        let paths =
            cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Importar favoritos HTML".into()) });
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            for path in paths {
                let result = cx.background_executor().spawn(async move { bookmark_html::read(&path) }).await;
                this.update_in(cx, |b, _, cx| {
                    if b.model.profile() != Some((false, profile)) {
                        return;
                    }
                    match result.and_then(|p| browser_core::import::import_bar(b.store(false), profile, &p)) {
                        Ok(out) => {
                            b.reload_bookmarks(cx);
                            b.set_pref(Pref::BookmarkBar, true, cx);
                            b.show_toast(format!("{} favoritos importados • {} ignorados", out.imported, out.skipped), None, cx);
                        }
                        Err(_) => b.show_toast("Não foi possível importar. Escolha um HTML de favoritos em UTF-8.", None, cx),
                    }
                })
                .ok();
            }
        })
        .detach();
    }
    fn visit_folder(&mut self, folder: Option<Id>, cx: &mut Context<Self>) {
        if let Some(m) = &mut self.manager {
            m.folder = folder;
            m.selected.clear();
            m.moving = false;
            m.query.update(cx, |q, cx| q.set_text("", cx));
            cx.notify();
        }
    }
    pub(crate) fn drop_marks(&mut self, source: Id, target: Id, place: browser_core::bookmarks::Place, cx: &mut Context<Self>) {
        use browser_core::bookmarks::Place;
        let Some(m) = self.manager.as_ref().filter(|m| m.selected.contains(&source)) else { return self.drop_bookmark(source, target, place, cx) };
        if m.selected.contains(&target) {
            return;
        }
        let Some(row) = self.bookmarks.iter().find(|r| r.id == target) else { return };
        let dest = match place {
            Place::Before | Place::After => row.parent_id,
            _ => Some(target),
        };
        let mut ids = self.bookmarks.iter().filter(|r| m.selected.contains(&r.id)).map(|r| r.id).collect::<Vec<_>>();
        // Move the following siblings after the selection in the same transaction.
        let siblings = self.bookmarks.iter().filter(|r| r.parent_id == dest && !m.selected.contains(&r.id)).map(|r| r.id);
        match place {
            Place::Into => {}
            Place::First => ids.extend(siblings),
            Place::Before | Place::After => ids.extend(siblings.skip_while(|i| *i != target).skip(usize::from(matches!(place, Place::After)))),
        }
        if Some(m.profile) == self.model.profile() && bookmark_html::move_many(self.store(m.profile.0), m.profile.1, &ids, dest).is_ok() {
            self.reload_bookmarks(cx);
            self.visit_folder(dest, cx);
        } else {
            self.show_toast("Destino inválido. Nenhum item foi movido.", None, cx);
        }
    }
    pub(crate) fn drop_at_end(&mut self, id: Id, dest: Option<Id>, cx: &mut Context<Self>) {
        if self.manager.as_ref().is_some_and(|m| m.selected.contains(&id)) {
            self.move_selected(dest, cx);
        } else {
            self.move_bookmark(id, dest, cx);
        }
    }
    fn move_selected(&mut self, folder: Option<Id>, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        if self.model.profile() != Some(m.profile) {
            return;
        }
        let ids = self.bookmarks.iter().filter(|b| m.selected.contains(&b.id)).map(|b| b.id).collect::<Vec<_>>();
        if bookmark_html::move_many(self.store(m.profile.0), m.profile.1, &ids, folder).is_ok() {
            self.reload_bookmarks(cx);
            self.visit_folder(folder, cx);
            self.show_toast(format!("{} itens movidos", ids.len()), None, cx);
        } else {
            self.show_toast("Destino inválido. Nenhum item foi movido.", None, cx);
        }
    }
    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        if self.model.profile() != Some(m.profile) {
            return;
        }
        let ids = self.bookmarks.iter().filter(|b| m.selected.contains(&b.id)).map(|b| b.id).collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        match bookmark_html::delete_many(self.store(m.profile.0), m.profile.1, &ids) {
            Ok(n) => {
                self.reload_bookmarks(cx);
                if let Some(m) = &mut self.manager {
                    m.selected.clear();
                    m.moving = false;
                }
                self.show_toast(format!("{n} itens excluídos"), None, cx);
                cx.notify();
            }
            Err(_) => self.show_toast("Não foi possível excluir os itens.", None, cx),
        }
    }
    fn open_selected_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        let urls = self.bookmarks.iter().filter(|b| m.selected.contains(&b.id)).filter_map(|b| b.url.clone()).collect::<Vec<_>>();
        if urls.is_empty() {
            return;
        }
        self.close_command(w, cx);
        for url in urls {
            self.open_url(&url, w, cx);
        }
    }
    fn sort_current_folder(&mut self, folder: Option<Id>, cx: &mut Context<Self>) {
        let Some(m) = &self.manager else { return };
        if self.model.profile() != Some(m.profile) {
            return;
        }
        let mut items = self
            .bookmarks
            .iter()
            .filter(|b| b.parent_id == folder)
            .map(|b| (b.id, b.url.is_some(), crate::browser::context::bar_label(b).to_lowercase()))
            .collect::<Vec<_>>();
        if items.len() < 2 {
            return;
        }
        items.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
        let ids = items.into_iter().map(|(id, _, _)| id).collect::<Vec<_>>();
        if bookmark_html::move_many(self.store(m.profile.0), m.profile.1, &ids, folder).is_ok() {
            self.reload_bookmarks(cx);
            self.show_toast("Pasta ordenada de A a Z", None, cx);
            cx.notify();
        }
    }
    pub(crate) fn export_html(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let html = bookmark_html::export_html(&self.bookmarks);
        let dir =
            std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("."));
        let path = cx.prompt_for_new_path(&dir, Some("favoritos-tarn.html"));
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(dest))) = path.await else { return };
            let ok = cx.background_executor().spawn(async move { std::fs::write(&dest, html) }).await.is_ok();
            this.update_in(cx, |b, _, cx| {
                if ok {
                    b.show_toast("Favoritos exportados em HTML.", None, cx);
                } else {
                    b.show_toast("Não foi possível salvar o arquivo HTML.", None, cx);
                }
            })
            .ok();
        })
        .detach();
    }
    fn restore_toolbar(&mut self, cx: &mut Context<Self>) {
        let Some((private, profile)) = self.model.profile() else { return };
        let ok = self
            .store(private)
            .batch(|db| {
                let all = db.bookmarks(profile)?;
                for id in legacy(&all) {
                    let parent = all.iter().find(|m| m.id == id).and_then(|m| m.parent_id);
                    for child in all.iter().filter(|m| m.parent_id == Some(id)) {
                        db.move_bookmark(child.id, None)?;
                    }
                    if !db.bookmarks(profile)?.iter().any(|m| m.parent_id == Some(id)) {
                        db.delete_bookmark(id)?;
                    }
                    if let Some(p) = parent
                        && !db.bookmarks(profile)?.iter().any(|m| m.parent_id == Some(p))
                    {
                        db.delete_bookmark(p)?;
                    }
                }
                Ok(())
            })
            .is_ok();
        if ok {
            self.reload_bookmarks(cx);
            self.visit_folder(None, cx);
            self.set_pref(Pref::BookmarkBar, true, cx);
        } else {
            self.show_toast("Não foi possível reorganizar a barra.", None, cx);
        }
    }
}
pub(crate) fn render(b: &mut Browser, w: &mut Window, cx: &mut Context<Browser>) -> gpui::AnyElement {
    let m = b.manager.as_ref().unwrap();
    if Some(m.profile) != b.model.profile() {
        b.close_command(w, cx);
        return div().into_any_element();
    }
    let folder = m.folder.filter(|id| b.bookmarks.iter().any(|m| m.id == *id && m.url.is_none()));
    let query = m.query.read(cx).text().trim().to_lowercase();
    let rows = b
        .bookmarks
        .iter()
        .filter(|r| {
            if query.is_empty() {
                r.parent_id == folder
            } else {
                r.url.as_ref().is_some_and(|s| s.to_lowercase().contains(&query) || r.title.to_lowercase().contains(&query))
            }
        })
        .collect::<Vec<_>>();
    let all_ids = rows.iter().map(|r| r.id).collect::<Vec<_>>();
    let total = all_ids.len();
    let loose = rows.iter().filter(|r| r.url.is_some()).map(|r| r.id).collect::<Vec<_>>();
    let folder_ids = rows.iter().filter(|r| r.url.is_none()).map(|r| r.id).collect::<Vec<_>>();
    let selected_links = rows.iter().filter(|r| r.url.is_some() && m.selected.contains(&r.id)).count();
    let count = m.selected.len();
    let mut nav = div().id("mark-nav").w(px(238.)).flex_none().h_full().overflow_y_scroll().p_2();
    let mut folders = vec![(None, 0usize, String::from("Barra de favoritos"))];
    let mut index = 0;
    let mut seen = std::collections::HashSet::new();
    while index < folders.len() {
        let (parent, depth, _) = folders[index];
        index += 1;
        let children = b
            .bookmarks
            .iter()
            .filter(|r| r.parent_id == parent && r.url.is_none() && seen.insert(r.id))
            .map(|r| (Some(r.id), depth + 1, crate::browser::context::bar_label(r)))
            .collect::<Vec<_>>();
        folders.splice(index..index, children);
    }
    for (id, depth, title) in folders {
        nav = nav.child(
            div()
                .id(("mark-dest", id.unwrap_or(0) as u64))
                .flex()
                .items_center()
                .gap_2()
                .pl(px(10. + depth.min(6) as f32 * 14.))
                .pr_2()
                .h(px(36.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(id == folder, |d| d.bg(Theme::accent_soft()))
                .hover(|s| s.bg(Theme::hover()))
                .child(icon(Icon::Folder, 15., Theme::muted()))
                .child(div().flex_1().min_w_0().one_line(title))
                .on_click(cx.listener(move |b, _, _, cx| {
                    if b.manager.as_ref().is_some_and(|m| m.moving) {
                        b.move_selected(id, cx);
                    } else {
                        b.visit_folder(id, cx);
                    }
                }))
                .drag_over::<DraggedBookmark>(|s, _, _, _| s.bg(Theme::accent_soft()))
                .on_drop(cx.listener(move |b, d: &DraggedBookmark, _, cx| {
                    if d.profile == b.model.profile() {
                        if b.manager.as_ref().is_some_and(|m| m.selected.contains(&d.id)) {
                            b.move_selected(id, cx);
                        } else {
                            b.move_bookmark(d.id, id, cx);
                        }
                    }
                })),
        );
    }
    let mut list = div().id("mark-pages").flex_1().min_h_0().overflow_y_scroll().p_2();
    if rows.is_empty() {
        list = list.child(div().p_4().text_color(Theme::muted()).child("Nenhum favorito aqui."));
    }
    for r in rows {
        let id = r.id;
        let selected = m.selected.contains(&id);
        let url = r.url.clone();
        let title = crate::browser::context::bar_label(r);
        let leading = match &url {
            Some(s) => site_icon(b, s, 16.),
            None => icon(Icon::Folder, 16., Theme::muted()).into_any_element(),
        };
        let row = div()
            .id(("manage-row", id as u64))
            .relative()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .h(px(40.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|s| s.bg(Theme::hover()))
            .when(selected, |d| d.bg(Theme::accent_soft()))
            .child(div().id(("select-mark", id as u64)).w(px(24.)).child(if selected { "☑" } else { "☐" }).on_click(cx.listener(move |b, _, _, cx| {
                cx.stop_propagation();
                if let Some(m) = &mut b.manager {
                    m.moving = false;
                    if selected {
                        m.selected.retain(|v| *v != id);
                    } else {
                        m.selected.push(id);
                    }
                    cx.notify();
                }
            })))
            .child(leading)
            .child(div().min_w_0().flex_1().one_line(title.clone()))
            .when_some(url.clone(), |d, s| d.child(div().flex_1().min_w_0().text_color(Theme::muted()).one_line(s)))
            .child(div().id(("mark-more", id as u64)).px_3().child("⋮").on_click(cx.listener(move |b, _, w, cx| {
                cx.stop_propagation();
                b.bar_menu(id, false, w, cx);
            })))
            .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, w, cx| b.bar_menu(id, false, w, cx)))
            .on_click(cx.listener(move |b, _, w, cx| {
                if let Some(url) = &url {
                    b.close_command(w, cx);
                    b.open_url(url, w, cx);
                } else {
                    b.visit_folder(Some(id), cx);
                }
            }));
        list = list.child(crate::sidebar::bookmark_drag(b, row, id, Some(false), r.url.is_none(), title.into(), cx));
    }
    let head = div()
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .child(div().w(px(205.)).text_size(px(19.)).child("Favoritos"))
        .child(field(m.query.focus_handle(cx).is_focused(w)).flex_1().child(m.query.clone()))
        .child(button("marks-html", "Importar HTML", false).on_click(cx.listener(|b, _, w, cx| b.import_html(w, cx))))
        .child(button("marks-export", "Exportar HTML", false).on_click(cx.listener(|b, _, w, cx| b.export_html(w, cx))))
        .child(button("marks-folder", "Nova pasta", false).on_click(cx.listener(move |b, _, w, cx| b.edit_bar(None, folder, true, w, cx))))
        .child(button("marks-close", "Fechar", false).on_click(cx.listener(|b, _, w, cx| b.close_command(w, cx))));
    let tools = div()
        .flex()
        .gap_2()
        .items_center()
        .flex_wrap()
        .p_2()
        .when(!all_ids.is_empty(), |d| {
            d.child(button("select-all", format!("Selecionar tudo ({})", all_ids.len()), false).on_click(cx.listener(move |b, _, _, cx| {
                if let Some(m) = &mut b.manager {
                    m.selected = all_ids.clone();
                    m.moving = false;
                    cx.notify();
                }
            })))
        })
        .when(!loose.is_empty(), |d| {
            d.child(button("select-loose", format!("Selecionar links ({})", loose.len()), false).on_click(cx.listener(move |b, _, _, cx| {
                if let Some(m) = &mut b.manager {
                    m.selected = loose.clone();
                    m.moving = false;
                    cx.notify();
                }
            })))
        })
        .when(!folder_ids.is_empty(), |d| {
            d.child(button("select-folders", format!("Selecionar pastas ({})", folder_ids.len()), false).on_click(cx.listener(move |b, _, _, cx| {
                if let Some(m) = &mut b.manager {
                    m.selected = folder_ids.clone();
                    m.moving = false;
                    cx.notify();
                }
            })))
        })
        .when(total > 1 && query.is_empty(), |d| {
            d.child(button("sort-az", "Ordenar A–Z", false).on_click(cx.listener(move |b, _, _, cx| b.sort_current_folder(folder, cx))))
        })
        .when(count > 0, |d| {
            d.child(button("move-selected", if m.moving { "Escolha o destino à esquerda".to_string() } else { format!("Mover {count} itens") }, true).on_click(
                cx.listener(|b, _, _, cx| {
                    if let Some(m) = &mut b.manager {
                        m.moving = !m.moving;
                        cx.notify();
                    }
                }),
            ))
            .when(selected_links > 0, |d| {
                d.child(
                    button("open-selected", format!("Abrir links ({selected_links})"), false).on_click(cx.listener(|b, _, w, cx| b.open_selected_links(w, cx))),
                )
            })
            .child(button("delete-selected", format!("Excluir ({count})"), false).on_click(cx.listener(|b, _, _, cx| b.delete_selected(cx))))
            .child(button("clear-marks", "Limpar seleção", false).on_click(cx.listener(|b, _, _, cx| {
                if let Some(m) = &mut b.manager {
                    m.selected.clear();
                    m.moving = false;
                    cx.notify();
                }
            })))
        })
        .when(!legacy(&b.bookmarks).is_empty(), |d| {
            d.child(button("restore-marks", "Trazer barra importada para o topo", false).on_click(cx.listener(|b, _, _, cx| b.restore_toolbar(cx))))
        });
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(Theme::panel())
        .text_size(px(13.))
        .child(head)
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(nav)
                .child(div().flex_1().min_w_0().flex().flex_col().bg(Theme::raised()).rounded(px(10.)).m_2().child(tools).child(list)),
        )
        .into_any_element()
}
