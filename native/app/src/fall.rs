//! Files dragged from another window. The window library only knows this under X11, so on Wayland
//! the program listens itself, on the same connection but with its own queue.
use crate::{app::Say, jobs::Post};
use egui::{Pos2, pos2};
use std::io::Read;
use std::os::fd::AsFd;
use std::path::PathBuf;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, backend::{Backend, ObjectId}, event_created_child, globals::{GlobalListContents, registry_queue_init}};
use wayland_client::protocol::{wl_data_device::{self, WlDataDevice}, wl_data_device_manager::{DndAction, WlDataDeviceManager}, wl_data_offer::{self, WlDataOffer}, wl_registry::WlRegistry, wl_seat::WlSeat};

const LIST: &str = "text/uri-list";
struct Fall { post: Post, offers: Vec<(ObjectId, bool)>, now: Option<(WlDataOffer, Pos2)> }

pub fn listen(cc: &eframe::CreationContext<'_>, post: Post) {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let Ok(h) = cc.display_handle() else { return };
    let RawDisplayHandle::Wayland(w) = h.as_raw() else { return };
    // The window library owns the display and keeps it until the program ends
    let c = Connection::from_backend(unsafe { Backend::from_foreign_display(w.display.as_ptr().cast()) });
    std::thread::spawn(move || {
        let Ok((globals, mut queue)) = registry_queue_init::<Fall>(&c) else { return };
        let q = queue.handle();
        let (Ok(seat), Ok(m)) = (globals.bind::<WlSeat, _, _>(&q, 1..=5, ()), globals.bind::<WlDataDeviceManager, _, _>(&q, 3..=3, ())) else { return };
        let _device = m.get_data_device(&seat, &q, ());
        let mut f = Fall { post, offers: vec![], now: None };
        while queue.blocking_dispatch(&mut f).is_ok() {}
    });
}
impl Dispatch<WlDataDevice, ()> for Fall {
    fn event(f: &mut Self, _: &WlDataDevice, e: wl_data_device::Event, _: &(), c: &Connection, _: &QueueHandle<Self>) {
        use wl_data_device::Event::*;
        match e {
            Enter { serial, x, y, id: Some(o), .. } => {
                if !f.offers.iter().any(|(i, files)| *i == o.id() && *files) { f.offers.retain(|(i, _)| *i != o.id()); o.destroy(); return; }
                if let Some((old, _)) = f.now.take() { f.offers.retain(|(i, _)| *i != old.id()); old.destroy(); }
                o.accept(serial, Some(LIST.into()));
                o.set_actions(DndAction::Copy, DndAction::Copy);
                let p = pos2(x as f32, y as f32);
                f.now = Some((o, p));
                f.post.say(Say::Over(Some(p)));
            }
            Motion { x, y, .. } => if let Some((_, p)) = &mut f.now { *p = pos2(x as f32, y as f32); f.post.say(Say::Over(Some(*p))); },
            Leave => if let Some((o, _)) = f.now.take() { f.offers.retain(|(i, _)| *i != o.id()); o.destroy(); f.post.say(Say::Over(None)); },
            Drop => if let Some((o, p)) = f.now.take() {
                f.offers.retain(|(i, _)| *i != o.id());
                if let Ok((mut read, write)) = std::io::pipe() {
                    o.receive(LIST.into(), write.as_fd());
                    let _ = c.flush();
                    drop(write);
                    let (post, c) = (f.post.clone(), c.clone());
                    // The other program may take its time
                    std::thread::spawn(move || {
                        let mut s = vec![];
                        let _ = read.by_ref().take(1 << 20).read_to_end(&mut s);
                        o.finish();
                        o.destroy();
                        let _ = c.flush();
                        post.say(Say::Fell(paths(&String::from_utf8_lossy(&s)), p));
                    });
                } else { o.destroy(); }
            },
            Selection { id } => { let keep = f.now.as_ref().map(|n| n.0.id()); f.offers.retain(|(i, _)| Some(i) == keep.as_ref()); if let Some(o) = id { o.destroy(); } }
            _ => {}
        }
    }
    event_created_child!(Fall, WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())]);
}
impl Dispatch<WlDataOffer, ()> for Fall {
    fn event(f: &mut Self, o: &WlDataOffer, e: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_offer::Event::Offer { mime_type } = e {
            let id = o.id();
            if !f.offers.iter().any(|x| x.0 == id) { f.offers.push((id.clone(), false)); }
            if mime_type == LIST && let Some(x) = f.offers.iter_mut().find(|x| x.0 == id) { x.1 = true; }
        }
    }
}
macro_rules! silent { ($($t:ty: $d:ty),*) => { $(impl Dispatch<$t, $d> for Fall { fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &$d, _: &Connection, _: &QueueHandle<Self>) {} })* } }
silent!(WlRegistry: GlobalListContents, WlSeat: (), WlDataDeviceManager: ());

/// The files of a list of addresses
fn paths(list: &str) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    list.lines().filter_map(|l| l.trim().strip_prefix("file://")).filter_map(|l| {
        let b = l[l.find('/')?..].as_bytes();
        let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
        while i < b.len() {
            match (b[i], b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) { (b'%', Some(v)) => { out.push(v); i += 3; } (v, _) => { out.push(v); i += 1; } }
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }).collect()
}
#[cfg(test)]
#[test]
fn addresses() {
    assert_eq!(paths("#x\r\nfile:///a/b%20c.mp4\r\nfile://pc/%C3%BC%.mov\r\nhttp://x/y\r\n"), [PathBuf::from("/a/b c.mp4"), PathBuf::from("/ü%.mov")]);
}
