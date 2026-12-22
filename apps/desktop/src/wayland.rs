//! winit 0.30 ignores Window::set_window_icon and focus_window on Wayland.
//! Use the optional xdg protocols on the window's own display. The app ID
//! and installed desktop entry remain the fallback on older compositors.
use eframe::egui::IconData;
use rustix::fs::{MemfdFlags, memfd_create};
use std::{fs::File, io::Write, os::fd::AsFd};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    backend::{Backend, ObjectId},
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_registry,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::{
    activation::v1::client::xdg_activation_v1::XdgActivationV1,
    shell::client::xdg_toplevel::XdgToplevel,
    toplevel_icon::v1::client::{
        xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
        xdg_toplevel_icon_v1::XdgToplevelIconV1,
    },
};
use winit::{
    platform::wayland::WindowExtWayland,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::Window,
};

struct Client;
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Client {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Client: ignore WlShm);
delegate_noop!(Client: WlShmPool);
delegate_noop!(Client: ignore WlBuffer);
delegate_noop!(Client: ignore XdgToplevelIconManagerV1);
delegate_noop!(Client: XdgToplevelIconV1);
delegate_noop!(Client: XdgActivationV1);

pub fn configure(
    window: &Window,
    icon: Option<&IconData>,
    token: Option<String>,
) -> anyhow::Result<bool> {
    let Some(toplevel) = window.xdg_toplevel() else {
        return Ok(false);
    };
    let RawDisplayHandle::Wayland(display) = window.display_handle()?.as_raw() else {
        return Ok(false);
    };
    // SAFETY: all guest objects are local to this call. The borrowed winit
    // window keeps the display, xdg_toplevel and wl_surface alive throughout.
    let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
    let conn = Connection::from_backend(backend);
    let (globals, queue) = registry_queue_init::<Client>(&conn)?;
    let qh = queue.handle();
    let activated = if let Some(token) = token
        && let RawWindowHandle::Wayland(raw) = window.window_handle()?.as_raw()
        && let Ok(activation) = globals.bind::<XdgActivationV1, _, _>(&qh, 1..=1, ())
    {
        // SAFETY: this is the live wl_surface of the same window and display.
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), raw.surface.as_ptr().cast())? };
        activation.activate(token, &WlSurface::from_id(&conn, id)?);
        activation.destroy();
        true
    } else {
        false
    };
    if let Some(data) = icon
        && let Ok(manager) = globals.bind::<XdgToplevelIconManagerV1, _, _>(&qh, 1..=1, ())
    {
        // SAFETY: winit supplies the xdg_toplevel proxy for this window.
        let id = unsafe { ObjectId::from_ptr(XdgToplevel::interface(), toplevel.as_ptr().cast())? };
        let top = XdgToplevel::from_id(&conn, id)?;
        let mut file = File::from(memfd_create("briskmic-icon", MemfdFlags::CLOEXEC)?);
        file.write_all(&shm_pixels(&data.rgba))?;
        let shm: WlShm = globals.bind(&qh, 1..=2, ())?;
        let pool = shm.create_pool(file.as_fd(), data.rgba.len() as i32, &qh, ());
        let size = data.width as i32;
        let buffer = pool.create_buffer(0, size, size, size * 4, Format::Argb8888, &qh, ());
        pool.destroy();
        if shm.version() >= 2 {
            shm.release();
        }
        let icon = manager.create_icon(&qh, ());
        icon.add_buffer(&buffer, 1);
        manager.set_icon(&top, Some(&icon));
        // The icon must outlive set_icon, and its buffer must outlive the icon.
        // The next normal frame commits the new icon along with the surface.
        icon.destroy();
        buffer.destroy();
        manager.destroy();
    }
    globals.destroy();
    conn.flush()?;
    Ok(activated)
}

// wl_shm ARGB8888 uses premultiplied components in native byte order.
fn shm_pixels(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u32::from(p[3]);
            let premul = |v: u8| (u32::from(v) * a + 127) / 255;
            (a << 24 | premul(p[0]) << 16 | premul(p[1]) << 8 | premul(p[2])).to_ne_bytes()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translucent_edges_are_premultiplied() {
        assert_eq!(
            shm_pixels(&[255, 128, 0, 128]),
            0x80804000_u32.to_ne_bytes()
        );
        assert_eq!(shm_pixels(&[255, 255, 255, 0]), [0; 4]);
    }
}
