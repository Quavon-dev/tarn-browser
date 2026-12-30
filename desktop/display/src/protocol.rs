// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What GTK may ask of the display. Requests a page has no use for are taken and ignored.

use std::sync::{Arc, Mutex, PoisonError};

use wayland_protocols::wp::fractional_scale::v1::server::{wp_fractional_scale_manager_v1 as fsm, wp_fractional_scale_v1 as fs};
use wayland_protocols::wp::text_input::zv3::server::{zwp_text_input_manager_v3 as tim, zwp_text_input_v3 as ti};
use wayland_protocols::wp::viewporter::server::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::shell::server::{xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_server::backend::{ClientId, ObjectId};
use wayland_server::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source, wl_keyboard, wl_output, wl_pointer,
    wl_region, wl_seat, wl_shm, wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum};

use crate::drag::{Given, Offered};
use crate::place::Place;
use crate::server::{Buffer, Core, Input, Region, Role, Surf};

type Init<'a> = DataInit<'a, Core>;
type Pool = Arc<Mutex<std::fs::File>>;

/// The largest side of a picture, in pixels.
const MAX_SIDE: i32 = 16_384;

pub fn globals(h: &DisplayHandle) {
    h.create_global::<Core, wl_compositor::WlCompositor, ()>(5, ());
    h.create_global::<Core, wl_subcompositor::WlSubcompositor, ()>(1, ());
    h.create_global::<Core, wl_shm::WlShm, ()>(1, ());
    h.create_global::<Core, wl_seat::WlSeat, ()>(5, ());
    h.create_global::<Core, wl_output::WlOutput, ()>(3, ());
    h.create_global::<Core, wl_data_device_manager::WlDataDeviceManager, ()>(3, ());
    h.create_global::<Core, xdg_wm_base::XdgWmBase, ()>(3, ());
    h.create_global::<Core, tim::ZwpTextInputManagerV3, ()>(1, ());
    h.create_global::<Core, wp_viewporter::WpViewporter, ()>(1, ());
    h.create_global::<Core, fsm::WpFractionalScaleManagerV1, ()>(1, ());
}

macro_rules! plain {
    ($($i:ty),* $(,)?) => { $(impl GlobalDispatch<$i, ()> for Core {
        fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, r: New<$i>, _: &(), init: &mut Init<'_>) {
            init.init(r, ());
        }
    })* };
}
plain!(
    wl_compositor::WlCompositor,
    wl_subcompositor::WlSubcompositor,
    wl_data_device_manager::WlDataDeviceManager,
    xdg_wm_base::XdgWmBase,
    tim::ZwpTextInputManagerV3,
    wp_viewporter::WpViewporter,
    fsm::WpFractionalScaleManagerV1,
);

macro_rules! silent {
    ($($i:ty: $data:ty),* $(,)?) => { $(impl Dispatch<$i, $data> for Core {
        fn request(_: &mut Self, _: &Client, _: &$i, _: <$i as Resource>::Request, _: &$data, _: &DisplayHandle, _: &mut Init<'_>) {}
    })* };
}
silent!(wl_output::WlOutput: (), wl_subsurface::WlSubsurface: (), wl_callback::WlCallback: (), wl_buffer::WlBuffer: Buffer);

macro_rules! dispatch {
    ($i:ty, $data:ty, |$core:ident, $r:ident, $request:ident, $d:ident, $init:ident| $body:expr) => {
        impl Dispatch<$i, $data> for Core {
            fn request($core: &mut Self, _: &Client, $r: &$i, $request: <$i as Resource>::Request, $d: &$data, _: &DisplayHandle, $init: &mut Init<'_>) {
                $body
            }
        }
    };
    ($i:ty, $data:ty, |$core:ident, $r:ident, $request:ident, $d:ident, $init:ident| $body:expr, gone $gone:expr) => {
        impl Dispatch<$i, $data> for Core {
            fn request($core: &mut Self, _: &Client, $r: &$i, $request: <$i as Resource>::Request, $d: &$data, _: &DisplayHandle, $init: &mut Init<'_>) {
                $body
            }

            fn destroyed(core: &mut Self, _: ClientId, r: &$i, data: &$data) {
                let gone: fn(&mut Core, &$i, &$data) = $gone;
                gone(core, r, data);
            }
        }
    };
}

impl GlobalDispatch<wl_shm::WlShm, ()> for Core {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, r: New<wl_shm::WlShm>, _: &(), init: &mut Init<'_>) {
        let shm = init.init(r, ());
        shm.format(wl_shm::Format::Argb8888);
        shm.format(wl_shm::Format::Xrgb8888);
    }
}

impl GlobalDispatch<wl_output::WlOutput, ()> for Core {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, r: New<wl_output::WlOutput>, _: &(), init: &mut Init<'_>) {
        let out = init.init(r, ());
        out.geometry(0, 0, 0, 0, wl_output::Subpixel::None, "Tarn".into(), "Tarn".into(), wl_output::Transform::Normal);
        out.mode(wl_output::Mode::Current | wl_output::Mode::Preferred, MAX_SIDE, MAX_SIDE, 60_000);
        out.scale(1);
        out.done();
    }
}

impl GlobalDispatch<wl_seat::WlSeat, ()> for Core {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, r: New<wl_seat::WlSeat>, _: &(), init: &mut Init<'_>) {
        let seat = init.init(r, ());
        seat.capabilities(wl_seat::Capability::Pointer | wl_seat::Capability::Keyboard);
        seat.name("tarn".into());
    }
}

dispatch!(wl_compositor::WlCompositor, (), |core, _r, request, _d, init| match request {
    wl_compositor::Request::CreateSurface { id } => {
        let res = init.init(id, ());
        core.surfs.insert(res.id(), Surf::new(res));
    }
    wl_compositor::Request::CreateRegion { id } => drop(init.init(id, Mutex::default())),
    _ => {}
});

dispatch!(wl_region::WlRegion, Mutex<Region>, |_core, _r, request, region, _init| {
    let (added, part) = match request {
        wl_region::Request::Add { x, y, width, height } => (true, [x, y, width, height]),
        wl_region::Request::Subtract { x, y, width, height } => (false, [x, y, width, height]),
        _ => return,
    };
    region.lock().unwrap_or_else(PoisonError::into_inner).push((added, part));
});

dispatch!(
    wl_surface::WlSurface,
    (),
    |core, r, request, _d, init| {
        let id = r.id();
        let Some(s) = core.surfs.get_mut(&id) else { return };
        match request {
            wl_surface::Request::Attach { buffer, x, y } => {
                s.attached = Some(buffer);
                s.moved = (s.moved.0 + x, s.moved.1 + y);
            }
            wl_surface::Request::Offset { x, y } => s.moved = (s.moved.0 + x, s.moved.1 + y),
            wl_surface::Request::Frame { callback } => {
                let done = init.init(callback, ());
                s.waiting.push(done);
            }
            wl_surface::Request::SetInputRegion { region } => {
                s.region = region.and_then(|r| r.data::<Mutex<Region>>().map(|r| r.lock().unwrap_or_else(PoisonError::into_inner).clone()));
            }
            wl_surface::Request::SetBufferScale { scale } => s.buffer_scale = scale.max(1),
            wl_surface::Request::Commit => core.commit(&id),
            _ => {}
        }
    },
    gone | core,
    r,
    _ | core.forget(&r.id())
);

dispatch!(wp_viewporter::WpViewporter, (), |_core, _r, request, _d, init| if let wp_viewporter::Request::GetViewport { id, surface } = request {
    init.init(id, surface.id());
});

dispatch!(wp_viewport::WpViewport, ObjectId, |core, _r, request, id, _init| {
    let Some(s) = core.surfs.get_mut(id) else { return };
    match request {
        wp_viewport::Request::SetDestination { width, height } => s.viewport = (width > 0 && height > 0).then_some((width, height)),
        wp_viewport::Request::Destroy => s.viewport = None,
        _ => {}
    }
});

dispatch!(fsm::WpFractionalScaleManagerV1, (), |core, _r, request, _d, init| if let fsm::Request::GetFractionalScale { id, surface } = request {
    let fractional = init.init(id, surface.id());
    if let Some(s) = core.surfs.get_mut(&surface.id()) {
        s.fractional = Some(fractional);
        core.scale_of(&surface.id());
    }
});

dispatch!(fs::WpFractionalScaleV1, ObjectId, |core, _r, _request, id, _init| if let Some(s) = core.surfs.get_mut(id) {
    s.fractional = None;
});

dispatch!(wl_shm::WlShm, (), |_core, _r, request, _d, init| if let wl_shm::Request::CreatePool { id, fd, .. } = request {
    init.init(id, Arc::new(Mutex::new(std::fs::File::from(fd))));
});

dispatch!(wl_shm_pool::WlShmPool, Pool, |_core, _r, request, pool, init| if let wl_shm_pool::Request::CreateBuffer {
    id,
    offset,
    width,
    height,
    stride,
    format,
} = request
{
    let (w, h) = (width.clamp(0, MAX_SIDE), height.clamp(0, MAX_SIDE));
    init.init(
        id,
        Buffer {
            pool: pool.clone(),
            offset: offset.max(0) as u64,
            w: w as usize,
            h: h as usize,
            stride: stride.max(w * 4) as usize,
            opaque: format == WEnum::Value(wl_shm::Format::Xrgb8888),
        },
    );
});

dispatch!(wl_subcompositor::WlSubcompositor, (), |_core, _r, request, _d, init| if let wl_subcompositor::Request::GetSubsurface { id, .. } = request {
    init.init(id, ());
});

dispatch!(wl_data_device_manager::WlDataDeviceManager, (), |core, _r, request, _d, init| match request {
    wl_data_device_manager::Request::CreateDataSource { id } => drop(init.init(id, Mutex::default())),
    wl_data_device_manager::Request::GetDataDevice { id, .. } => {
        let device = init.init(id, ());
        core.send_offer(&device);
        core.devices.push(device);
    }
    _ => {}
});

dispatch!(wl_data_source::WlDataSource, Mutex<Offered>, |_core, _r, request, offered, _init| {
    let mut offered = offered.lock().unwrap_or_else(PoisonError::into_inner);
    match request {
        wl_data_source::Request::Offer { mime_type } => offered.formats.push(mime_type),
        wl_data_source::Request::SetActions { dnd_actions: WEnum::Value(actions) } => offered.actions = Some(actions),
        _ => {}
    }
});

dispatch!(
    wl_data_device::WlDataDevice,
    (),
    |core, _r, request, _d, _init| match request {
        wl_data_device::Request::SetSelection { source, .. } => core.copied(source),
        wl_data_device::Request::StartDrag { source: Some(source), origin, icon, serial } => core.drag_starts(source, &origin, icon, serial),
        _ => {}
    },
    gone | core,
    r,
    _ | core.devices.retain(|d| d != r)
);

dispatch!(wl_data_offer::WlDataOffer, Given, |core, r, request, given, _init| match request {
    wl_data_offer::Request::Receive { mime_type, fd } => given.send(mime_type, fd),
    wl_data_offer::Request::Accept { mime_type, .. } => core.drag_accepted(r, mime_type),
    wl_data_offer::Request::SetActions { dnd_actions: WEnum::Value(wanted), preferred_action: WEnum::Value(best) } => core.drag_acts(r, wanted, best),
    wl_data_offer::Request::Finish => given.finished(),
    _ => {}
});

dispatch!(wl_seat::WlSeat, (), |core, _r, request, _d, init| match request {
    wl_seat::Request::GetPointer { id } => core.pointers.push(init.init(id, ())),
    wl_seat::Request::GetKeyboard { id } => {
        let keyboard = init.init(id, ());
        core.send_keymap(&keyboard);
        keyboard.repeat_info(0, 0);
        core.keyboards.push(keyboard);
        core.keys = None;
        core.focus_keys();
    }
    _ => {}
});

dispatch!(wl_pointer::WlPointer, (), |_core, _r, _request, _d, _init| {}, gone | core, r, _ | core.pointers.retain(|p| p != r));
dispatch!(wl_keyboard::WlKeyboard, (), |_core, _r, _request, _d, _init| {}, gone | core, r, _ | core.keyboards.retain(|k| k != r));

dispatch!(xdg_wm_base::XdgWmBase, (), |core, r, request, _d, init| match request {
    xdg_wm_base::Request::CreatePositioner { id } => drop(init.init(id, Mutex::default())),
    xdg_wm_base::Request::GetXdgSurface { id, surface } => {
        core.shell = Some(r.clone());
        let xdg = init.init(id, surface.id());
        if let Some(s) = core.surfs.get_mut(&surface.id()) {
            s.xdg = Some(xdg);
            s.configured = false;
            s.geometry = None;
        }
    }
    xdg_wm_base::Request::Pong { serial } => core.answered(serial),
    _ => {}
});

dispatch!(xdg_positioner::XdgPositioner, Mutex<Place>, |_core, _r, request, place, _init| {
    use xdg_positioner::Request as R;
    let mut p = place.lock().unwrap_or_else(PoisonError::into_inner);
    match request {
        R::SetSize { width, height } => p.size = (width, height),
        R::SetAnchorRect { x, y, width, height } => p.rect = (x, y, width, height),
        R::SetAnchor { anchor: WEnum::Value(a) } => p.anchor = a as u32,
        R::SetGravity { gravity: WEnum::Value(g) } => p.gravity = g as u32,
        R::SetOffset { x, y } => p.offset = (x, y),
        _ => {}
    }
});

fn place_of(positioner: &xdg_positioner::XdgPositioner) -> Place {
    positioner.data::<Mutex<Place>>().map(|p| *p.lock().unwrap_or_else(PoisonError::into_inner)).unwrap_or_default()
}

dispatch!(xdg_surface::XdgSurface, ObjectId, |core, _r, request, id, init| match request {
    xdg_surface::Request::GetToplevel { id: new } => {
        let top = init.init(new, id.clone());
        if let Some(s) = core.surfs.get_mut(id) {
            s.role = Role::Page;
            s.top = Some(top);
        }
    }
    xdg_surface::Request::GetPopup { id: new, parent, positioner } => {
        let popup = init.init(new, id.clone());
        let parent = parent.and_then(|p| p.data::<ObjectId>().cloned());
        let page = parent.as_ref().and_then(|p| core.surfs.get(p)).map(|p| p.page.clone()).unwrap_or_default();
        if let Some(s) = core.surfs.get_mut(id) {
            s.role = Role::Menu;
            s.popup = Some(popup);
            s.parent = parent;
            s.page = page;
            s.grabs = false;
        }
        core.place(id, place_of(&positioner));
        core.scale_of(id);
    }
    xdg_surface::Request::SetWindowGeometry { x, y, width, height } => {
        if let Some(s) = core.surfs.get_mut(id) {
            let (left, top) = s.origin();
            s.geometry = Some((x, y, width, height));
            if s.role == Role::Menu {
                s.at = (left - x, top - y);
            }
        }
    }
    _ => {}
});

dispatch!(
    xdg_toplevel::XdgToplevel,
    ObjectId,
    |core, _r, request, id, _init| {
        let full = match request {
            xdg_toplevel::Request::SetTitle { title } => return core.name(id, title),
            xdg_toplevel::Request::SetFullscreen { .. } => true,
            xdg_toplevel::Request::UnsetFullscreen => false,
            _ => return,
        };
        let page = core.surfs.get(id).map(|s| s.page.clone()).unwrap_or_default();
        if let Some(page) = core.pages.get_mut(&page) {
            page.full = full;
            core.configure(id);
        }
    },
    gone | core,
    _,
    id | {
        core.hide(id);
        if let Some(s) = core.surfs.get_mut(id) {
            (s.top, s.role) = (None, Role::None);
        }
    }
);

dispatch!(
    xdg_popup::XdgPopup,
    ObjectId,
    |core, _r, request, id, _init| match request {
        xdg_popup::Request::Grab { .. } => {
            if let Some(s) = core.surfs.get_mut(id) {
                s.grabs = true;
            }
        }
        xdg_popup::Request::Reposition { positioner, token } => {
            core.place(id, place_of(&positioner));
            if let Some(popup) = core.surfs.get(id).and_then(|s| s.popup.as_ref()) {
                popup.repositioned(token);
            }
            core.configure(id);
        }
        _ => {}
    },
    gone | core,
    _,
    id | {
        core.hide(id);
        if let Some(s) = core.surfs.get_mut(id) {
            (s.popup, s.role) = (None, Role::None);
        }
    }
);

dispatch!(tim::ZwpTextInputManagerV3, (), |core, _r, request, _d, init| if let tim::Request::GetTextInput { id, .. } = request {
    let res = init.init(id, ());
    if let Some(s) = core.field() {
        res.enter(&s.res);
    }
    core.inputs.push(Input { res, serial: 0, on: false, caret: [0; 4] });
});

dispatch!(
    ti::ZwpTextInputV3,
    (),
    |core, r, request, _d, _init| {
        let field = core.field().map(|s| (s.page.clone(), s.at));
        let Some(input) = core.inputs.iter_mut().find(|i| i.res == *r) else { return };
        match request {
            ti::Request::Enable => input.on = field.is_some(),
            ti::Request::Disable => input.on = false,
            ti::Request::SetCursorRectangle { x, y, width, height } => input.caret = [x, y, width, height],
            ti::Request::Commit => {
                input.serial += 1;
                let [x, y, w, h] = input.caret;
                let caret = field.filter(|_| input.on).map(|(page, at)| (page, [at.0 + x, at.1 + y, w, h]));
                core.set_caret(caret);
            }
            _ => {}
        }
    },
    gone | core,
    r,
    _ | core.inputs.retain(|i| i.res != *r)
);
