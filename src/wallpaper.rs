//! Shows an `.asciiw` on the Wayland background layer (wlr-layer-shell), through shared
//! memory: this process never opens a GPU context.

use crate::bloom::Bloom;
use crate::effect::Effects;
use crate::format::{Cell, Reader};
use crate::render::{Drawn, Renderer};
use anyhow::{Context, Result, bail};
use memmap2::MmapMut;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::fs::File;
use std::os::fd::AsFd;
use std::path::Path;
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_buffer, wl_callback, wl_compositor, wl_output, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, backend::WaylandError, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};
use zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1};
use zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1};

/// A buffer remembers what is drawn on it, so only the difference is redrawn.
struct Buffer {
    wl: wl_buffer::WlBuffer,
    map: MmapMut,
    drawn: Drawn,
    busy: bool,
}

impl Buffer {
    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: any bit pattern is a valid u32, and align_to_mut takes care of alignment.
        let (head, px, _) = unsafe { self.map.align_to_mut::<u32>() };
        debug_assert!(head.is_empty());
        px
    }
}

struct Canvas {
    renderer: Renderer,
    bloom: Option<Bloom>,
    buffers: Vec<Buffer>,
    size: (i32, i32),
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.buffers.iter().for_each(|b| b.wl.destroy());
    }
}

struct Screen {
    output: wl_output::WlOutput,
    global: u32,
    name: String,
    scale: i32,
    /// Resolution in pixels, for `monitors`.
    mode: (i32, i32),
    surface: Option<(wl_surface::WlSurface, ZwlrLayerSurfaceV1)>,
    /// Logical size requested by the compositor.
    size: (i32, i32),
    canvas: Option<Canvas>,
    /// What is on screen now; empty = nothing yet.
    shown: Drawn,
    /// Waiting for the compositor to request the next frame. With no request (hidden screen), everything stops.
    waiting: bool,
}

impl Screen {
    fn close(&mut self) {
        self.canvas = None;
        self.shown = Drawn::default();
        self.waiting = false;
        self.size = (0, 0);
        if let Some((surface, layer)) = self.surface.take() {
            layer.destroy();
            surface.destroy();
        }
    }

    fn ready(&self) -> bool {
        self.surface.is_some() && self.size.0 > 0 && !self.waiting && self.canvas.as_ref().is_none_or(|c| c.buffers.iter().any(|b| !b.busy))
    }
}

#[derive(Default)]
struct Globals {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    shell: Option<ZwlrLayerShellV1>,
}

struct State {
    globals: Globals,
    /// Without an animation, only queries the monitors.
    player: Option<Player>,
    wanted: Vec<String>,
    screens: Vec<Screen>,
}

struct Player {
    reader: Reader,
    cells: Vec<Cell>,
    effects: Effects,
}

pub struct Monitor {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub scale: i32,
}

/// Connects and waits for the compositor to describe the monitors.
fn connect(wanted: Vec<String>, player: Option<Player>) -> Result<(Connection, wayland_client::EventQueue<State>, State)> {
    let conn = Connection::connect_to_env().context("connecting to Wayland")?;
    let mut queue = conn.new_event_queue();
    conn.display().get_registry(&queue.handle(), ());
    let mut st = State {
        globals: Globals::default(),
        player,
        wanted,
        screens: vec![],
    };
    queue.roundtrip(&mut st)?;
    if st.globals.compositor.is_none() || st.globals.shm.is_none() || st.globals.shell.is_none() {
        bail!("the compositor does not support wlr-layer-shell (GNOME, for example, does not)");
    }
    queue.roundtrip(&mut st)?;
    Ok((conn, queue, st))
}

pub fn monitors() -> Result<Vec<Monitor>> {
    let (_, _, st) = connect(vec![], None)?;
    Ok(st
        .screens
        .into_iter()
        .map(|s| Monitor {
            name: s.name,
            width: s.mode.0,
            height: s.mode.1,
            scale: s.scale,
        })
        .collect())
}

pub fn run(file: &Path, outputs: Vec<String>, effects: Effects) -> Result<()> {
    let reader = Reader::open(file)?;
    let cells = vec![Cell::default(); reader.header.cells()];
    let period = Duration::from_secs_f64(1000.0 / reader.header.fps_milli as f64);

    let animated = reader.header.frames > 1;
    let mut player = Player { reader, cells, effects };
    player.reader.next_frame(&mut player.cells)?;
    let (conn, mut queue, mut st) = connect(outputs, Some(player))?;
    let qh = queue.handle();
    st.open_surfaces(&qh);
    if !st.wanted.is_empty() && !st.screens.iter().any(|s| s.surface.is_some()) {
        let names: Vec<_> = st.screens.iter().map(|s| s.name.as_str()).collect();
        eprintln!(
            "warning: monitor {} not found (available: {}); waiting for it to appear",
            st.wanted.join(", "),
            names.join(", ")
        );
    }

    let mut due = Instant::now() + period;
    loop {
        // Advance only if some screen is ready to receive a frame.
        let now = Instant::now();
        if animated && now >= due && st.screens.iter().any(Screen::ready) {
            if let Some(p) = &mut st.player {
                p.reader.next_frame(&mut p.cells)?;
            }
            due += period;
            if due < now {
                due = now + period; // back from a pause: do not try to catch up
            }
        }
        for i in 0..st.screens.len() {
            st.draw(i, &qh)?;
        }
        let timeout = (animated && st.screens.iter().any(Screen::ready)).then(|| due.saturating_duration_since(Instant::now()));
        wait(&conn, &mut queue, &mut st, timeout)?;
    }
}

/// Sleeps until a compositor event arrives or the timeout expires.
fn wait(conn: &Connection, queue: &mut wayland_client::EventQueue<State>, st: &mut State, timeout: Option<Duration>) -> Result<()> {
    if queue.dispatch_pending(st)? > 0 {
        return Ok(());
    }
    let mut events = PollFlags::IN;
    match conn.flush() {
        Ok(()) => {}
        Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => events |= PollFlags::OUT,
        Err(e) => return Err(e.into()),
    }
    let Some(guard) = queue.prepare_read() else { return Ok(()) };
    let timeout = timeout.map(|t| Timespec {
        tv_sec: t.as_secs() as _,
        tv_nsec: t.subsec_nanos() as _,
    });
    let readable = {
        let fd = guard.connection_fd();
        let mut fds = [PollFd::new(&fd, events)];
        match poll(&mut fds, timeout.as_ref()) {
            Ok(_) => fds[0].revents().intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR),
            Err(rustix::io::Errno::INTR) => false,
            Err(e) => return Err(e.into()),
        }
    };
    if readable {
        match guard.read() {
            Ok(_) => {}
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e).context("Wayland connection closed"),
        }
        queue.dispatch_pending(st)?;
    }
    Ok(())
}

impl State {
    fn open_surfaces(&mut self, qh: &QueueHandle<Self>) {
        if self.player.is_none() {
            return;
        }
        let (Some(compositor), Some(shell)) = (&self.globals.compositor, &self.globals.shell) else {
            return;
        };
        for s in &mut self.screens {
            if s.surface.is_some() || s.name.is_empty() || !(self.wanted.is_empty() || self.wanted.contains(&s.name)) {
                continue;
            }
            let surface = compositor.create_surface(qh, ());
            let layer = shell.get_layer_surface(&surface, Some(&s.output), Layer::Background, "kaban".into(), qh, ());
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            // Empty region: clicks pass straight through.
            let region = compositor.create_region(qh, ());
            surface.set_input_region(Some(&region));
            region.destroy();
            surface.commit();
            s.surface = Some((surface, layer));
        }
    }

    fn draw(&mut self, i: usize, qh: &QueueHandle<Self>) -> Result<()> {
        let Some(Player { reader, cells, effects }) = &self.player else {
            return Ok(());
        };
        let s = &mut self.screens[i];
        if !s.ready() || s.shown.cells == *cells {
            return Ok(());
        }
        let Some((surface, _)) = &s.surface else { return Ok(()) };
        let size = (s.size.0 * s.scale, s.size.1 * s.scale);
        if s.canvas.as_ref().is_none_or(|c| c.size != size) {
            let shm = self.globals.shm.as_ref().context("wl_shm")?;
            s.canvas = Some(canvas(shm, reader, size, *effects, qh)?);
            s.shown = Drawn::default();
        }
        let Some(canvas) = &mut s.canvas else { return Ok(()) };
        let Some(buffer) = canvas.buffers.iter_mut().find(|b| !b.busy) else {
            return Ok(());
        };

        let mut drawn = std::mem::take(&mut buffer.drawn);
        if let Some(bloom) = &mut canvas.bloom {
            bloom.update(cells);
        }
        let glow = canvas.bloom.as_ref().map_or(&[][..], Bloom::glow);
        canvas.renderer.update(buffer.pixels(), &mut drawn, cells, glow);
        buffer.drawn = drawn;

        surface.set_buffer_scale(s.scale);
        surface.attach(Some(&buffer.wl), 0, 0);
        if s.shown.cells.is_empty() {
            surface.damage_buffer(0, 0, size.0, size.1);
            s.shown = Drawn {
                cells: cells.clone(),
                glow: glow.to_vec(),
            };
        } else {
            canvas
                .renderer
                .damage(&s.shown, cells, glow, |r| surface.damage_buffer(r.x, r.y, r.w, r.h));
            s.shown.cells.copy_from_slice(cells);
            s.shown.glow.copy_from_slice(glow);
        }
        surface.frame(qh, surface.id().protocol_id());
        surface.commit();
        buffer.busy = true;
        s.waiting = true;
        Ok(())
    }
}

/// Two buffers: one on screen, the other to draw on.
fn canvas(shm: &wl_shm::WlShm, reader: &Reader, size: (i32, i32), effects: Effects, qh: &QueueHandle<State>) -> Result<Canvas> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let renderer = Renderer::new(&reader.header, w, h, effects)?;
    let bytes = w * h * 4;
    let mut buffers = Vec::new();
    for _ in 0..2 {
        let file = File::from(rustix::fs::memfd_create("kaban", rustix::fs::MemfdFlags::CLOEXEC)?);
        file.set_len(bytes as u64)?;
        // SAFETY: the memfd is anonymous; only the compositor also maps it, and only for reading.
        let map = unsafe { MmapMut::map_mut(&file)? };
        let pool = shm.create_pool(file.as_fd(), bytes as i32, qh, ());
        let wl = pool.create_buffer(0, size.0, size.1, size.0 * 4, wl_shm::Format::Xrgb8888, qh, ());
        pool.destroy();
        let mut b = Buffer {
            wl,
            map,
            drawn: renderer.undrawn(),
            busy: false,
        };
        renderer.clear(b.pixels());
        buffers.push(b);
    }
    Ok(Canvas {
        bloom: renderer.bloom(),
        renderer,
        buffers,
        size,
    })
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(st: &mut Self, reg: &wl_registry::WlRegistry, ev: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        match ev {
            wl_registry::Event::Global { name, interface, version } => match interface.as_str() {
                "wl_compositor" if version >= 4 => st.globals.compositor = Some(reg.bind(name, 4, qh, ())),
                "wl_shm" => st.globals.shm = Some(reg.bind(name, 1, qh, ())),
                "zwlr_layer_shell_v1" => st.globals.shell = Some(reg.bind(name, version.min(4), qh, ())),
                "wl_output" if version >= 4 => st.screens.push(Screen {
                    output: reg.bind(name, 4, qh, ()),
                    global: name,
                    name: String::new(),
                    scale: 1,
                    mode: (0, 0),
                    surface: None,
                    size: (0, 0),
                    canvas: None,
                    shown: Drawn::default(),
                    waiting: false,
                }),
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => st.screens.retain_mut(|s| {
                if s.global == name {
                    s.close();
                    s.output.release();
                }
                s.global != name
            }),
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(st: &mut Self, out: &wl_output::WlOutput, ev: wl_output::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let Some(s) = st.screens.iter_mut().find(|s| s.output == *out) else {
            return;
        };
        match ev {
            wl_output::Event::Name { name } => s.name = name,
            wl_output::Event::Mode {
                flags: WEnum::Value(f),
                width,
                height,
                ..
            } if f.contains(wl_output::Mode::Current) => s.mode = (width, height),
            wl_output::Event::Scale { factor } => s.scale = factor.max(1),
            wl_output::Event::Done => st.open_surfaces(qh),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(st: &mut Self, layer: &ZwlrLayerSurfaceV1, ev: zwlr_layer_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(s) = st.screens.iter_mut().find(|s| s.surface.as_ref().is_some_and(|(_, l)| l == layer)) else {
            return;
        };
        match ev {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                let size = (width as i32, height as i32);
                if s.size != size {
                    s.size = size;
                    s.shown = Drawn::default();
                    s.waiting = false;
                }
            }
            zwlr_layer_surface_v1::Event::Closed => s.close(),
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for State {
    fn event(st: &mut Self, buf: &wl_buffer::WlBuffer, ev: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = ev {
            let mut all = st.screens.iter_mut().filter_map(|s| s.canvas.as_mut()).flat_map(|c| &mut c.buffers);
            if let Some(b) = all.find(|b| b.wl == *buf) {
                b.busy = false;
            }
        }
    }
}

/// The data is the id of the surface that requested the frame.
impl Dispatch<wl_callback::WlCallback, u32> for State {
    fn event(st: &mut Self, _: &wl_callback::WlCallback, ev: wl_callback::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_callback::Event::Done { .. } = ev
            && let Some(s) = st
                .screens
                .iter_mut()
                .find(|s| s.surface.as_ref().is_some_and(|(w, _)| w.id().protocol_id() == *id))
        {
            s.waiting = false;
        }
    }
}

// XRGB8888 is mandatory in the protocol; there is no format to negotiate.
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: wl_compositor::WlCompositor);
delegate_noop!(State: wl_region::WlRegion);
delegate_noop!(State: wl_shm_pool::WlShmPool);
delegate_noop!(State: ZwlrLayerShellV1);
