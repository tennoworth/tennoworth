//! Native Wayland presentation for the relic reward overlay and in-game notices.
//!
//! A regular `xdg_toplevel` cannot promise stacking or non-activation under
//! Wayland. This backend uses layer-shell for compositor-owned semantics and
//! keeps the existing Tauri window as the compatibility fallback.
//!
//! The reward and notice cards are separate layer surfaces with their own
//! workers, so hiding one can never take the other down.

use std::ffi::CString;
use std::fs::File;
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;

use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface, Operator};
use memmap2::MmapMut;
use rustix::event::{poll, PollFd, PollFlags};
use rustix::fs::{ftruncate, memfd_create, MemfdFlags};
use rustix::time::Timespec;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{
    wl_buffer::{self, WlBuffer},
    wl_compositor::WlCompositor,
    wl_output::{self, WlOutput},
    wl_region::WlRegion,
    wl_registry::{self, WlRegistry},
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    zxdg_output_v1::{self, ZxdgOutputV1},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use crate::overlay::notice::GameNotice;
use crate::overlay::RelicOverlayResult;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
const BUFFER_COUNT: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct XOutput {
    name: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// What a layer surface draws.
#[derive(Debug, Clone)]
enum Content {
    Relic(RelicOverlayResult),
    Notice(GameNotice),
}

/// The two independent surfaces this backend can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Relic,
    Notice,
}

impl Slot {
    fn client(self) -> &'static Mutex<Option<ClientHandle>> {
        match self {
            Self::Relic => &CLIENT,
            Self::Notice => &NOTICE_CLIENT,
        }
    }

    fn namespace(self) -> &'static str {
        match self {
            Self::Relic => "tennoworth-relic-overlay",
            Self::Notice => "tennoworth-game-notice",
        }
    }

    fn thread_name(self) -> &'static str {
        match self {
            Self::Relic => "relic-wayland-overlay",
            Self::Notice => "notice-wayland-overlay",
        }
    }
}

enum Command {
    Show {
        geometry: OverlayGeometry,
        x_output: Option<XOutput>,
        content: Content,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    Update {
        content: Content,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    Hide,
}

struct ClientHandle {
    tx: mpsc::Sender<Command>,
    active: Arc<AtomicBool>,
}

static CLIENT: LazyLock<Mutex<Option<ClientHandle>>> = LazyLock::new(|| Mutex::new(None));
static NOTICE_CLIENT: LazyLock<Mutex<Option<ClientHandle>>> = LazyLock::new(|| Mutex::new(None));

pub fn available() -> bool {
    crate::gamescope::overlay_wayland_display().is_some() && ensure_client(Slot::Relic).is_ok()
}

/// The session's compositor through libwayland's own lookup; in Gaming Mode,
/// gamescope's socket, which apps are not pointed at but which offers layer-shell.
fn connect() -> Result<Connection, String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Connection::connect_to_env()
            .map_err(|error| format!("connecting to the Wayland compositor: {error}"));
    }
    crate::gamescope::connect_wayland()
}

pub fn show(geometry: OverlayGeometry, result: &RelicOverlayResult) -> Result<(), String> {
    show_content(Slot::Relic, geometry, Content::Relic(result.clone()))
}

/// Show an in-game notice on its own layer surface.
pub fn show_notice(geometry: OverlayGeometry, notice: &GameNotice) -> Result<(), String> {
    show_content(Slot::Notice, geometry, Content::Notice(notice.clone()))
}

pub fn hide_notice() {
    hide_slot(Slot::Notice);
}

fn show_content(slot: Slot, geometry: OverlayGeometry, content: Content) -> Result<(), String> {
    ensure_client(slot)?;
    let guard = slot
        .client()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let client = guard
        .as_ref()
        .ok_or_else(|| "Wayland overlay worker is unavailable".to_string())?;
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    client
        .tx
        .send(Command::Show {
            geometry,
            x_output: x_output_for_geometry(geometry),
            content,
            reply: reply_tx,
        })
        .map_err(|_| "Wayland overlay worker stopped".to_string())?;
    let outcome = reply_rx
        .recv_timeout(COMMAND_TIMEOUT)
        .map_err(|_| "Wayland overlay timed out while mapping the layer surface".to_string())?;
    if outcome.is_ok() {
        client.active.store(true, Ordering::Release);
    }
    outcome
}

pub fn update(result: &RelicOverlayResult) -> Result<bool, String> {
    let mut guard = CLIENT.lock().unwrap_or_else(|error| error.into_inner());
    let Some(client) = guard.as_mut() else {
        return Ok(false);
    };
    if !client.active.load(Ordering::Acquire) {
        return Ok(false);
    }
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    client
        .tx
        .send(Command::Update {
            content: Content::Relic(result.clone()),
            reply: reply_tx,
        })
        .map_err(|_| "Wayland overlay worker stopped".to_string())?;
    reply_rx
        .recv_timeout(COMMAND_TIMEOUT)
        .map_err(|_| "Wayland overlay timed out while updating the layer surface".to_string())??;
    Ok(true)
}

pub fn hide() {
    hide_slot(Slot::Relic);
}

fn hide_slot(slot: Slot) {
    let guard = slot
        .client()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(client) = guard.as_ref() {
        client.active.store(false, Ordering::Release);
        let _ = client.tx.send(Command::Hide);
    }
}

pub fn is_active() -> bool {
    CLIENT
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .is_some_and(|client| client.active.load(Ordering::Acquire))
}

fn ensure_client(slot: Slot) -> Result<(), String> {
    let mut guard = slot
        .client()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let active = Arc::new(AtomicBool::new(false));
        let thread_active = active.clone();
        std::thread::Builder::new()
            .name(slot.thread_name().into())
            .spawn(move || {
                let result = run_worker(slot, rx, thread_active.clone(), &ready_tx);
                thread_active.store(false, Ordering::Release);
                if let Err(error) = result {
                    let _ = ready_tx.try_send(Err(error.clone()));
                    tracing::warn!("Wayland {} stopped: {error}", slot.namespace());
                }
            })
            .map_err(|error| format!("starting Wayland overlay worker: {error}"))?;
        ready_rx
            .recv_timeout(COMMAND_TIMEOUT)
            .map_err(|_| "Wayland overlay worker initialization timed out".to_string())??;
        *guard = Some(ClientHandle { tx, active });
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct OutputInfo {
    output: WlOutput,
    name: String,
    logical_x: i32,
    logical_y: i32,
    logical_width: u32,
    logical_height: u32,
    mode_width: u32,
    mode_height: u32,
    scale: i32,
}

impl OutputInfo {
    fn ready(&self) -> bool {
        self.logical_width > 0 && self.logical_height > 0
    }

    /// gamescope (Steam Gaming Mode) has no xdg-output; its one output's
    /// logical size is then the current mode over the integer scale.
    fn fill_logical_size_from_mode(&mut self) {
        if !self.ready() {
            (self.logical_width, self.logical_height) =
                logical_size_from_mode(self.mode_width, self.mode_height, self.scale);
        }
    }
}

fn logical_size_from_mode(mode_width: u32, mode_height: u32, scale: i32) -> (u32, u32) {
    let scale = u32::try_from(scale.max(1)).unwrap_or(1);
    (mode_width / scale, mode_height / scale)
}

struct BufferSlot {
    buffer: WlBuffer,
    image: ImageSurface,
    busy: bool,
}

struct SurfaceState {
    surface: WlSurface,
    layer_surface: ZwlrLayerSurfaceV1,
    viewport: Option<WpViewport>,
    fractional_scale: Option<WpFractionalScaleV1>,
    logical_width: i32,
    logical_height: i32,
    /// Where the card's rectangle sits inside the surface: the whole surface,
    /// except under gamescope, which ignores layer-shell margins and draws every
    /// layer surface at the output's corner.
    inset: (i32, i32, i32, i32),
    scale_120: u32,
    configured: bool,
    content: Content,
    buffers: Vec<BufferSlot>,
}

struct WaylandState {
    slot: Slot,
    qh: QueueHandle<WaylandState>,
    compositor: WlCompositor,
    shm: WlShm,
    layer_shell: ZwlrLayerShellV1,
    viewporter: Option<WpViewporter>,
    fractional_scale_manager: Option<WpFractionalScaleManagerV1>,
    outputs: Vec<OutputInfo>,
    surface: Option<SurfaceState>,
}

fn run_worker(
    slot: Slot,
    rx: mpsc::Receiver<Command>,
    active: Arc<AtomicBool>,
    ready_tx: &mpsc::SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let connection = connect()?;
    let (globals, mut event_queue) = registry_queue_init::<WaylandState>(&connection)
        .map_err(|error| format!("reading Wayland globals: {error}"))?;
    let qh = event_queue.handle();
    let compositor = globals
        .bind::<WlCompositor, _, _>(&qh, 4..=6, ())
        .map_err(|error| format!("Wayland compositor protocol unavailable: {error}"))?;
    let shm = globals
        .bind::<WlShm, _, _>(&qh, 1..=2, ())
        .map_err(|error| format!("Wayland shared-memory protocol unavailable: {error}"))?;
    let layer_shell = globals
        .bind::<ZwlrLayerShellV1, _, _>(&qh, 1..=5, ())
        .map_err(|error| format!("Wayland layer-shell protocol unavailable: {error}"))?;
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let fractional_scale_manager = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let xdg_output_manager = globals
        .bind::<ZxdgOutputManagerV1, _, _>(&qh, 1..=3, ())
        .ok();

    let mut state = WaylandState {
        slot,
        qh: qh.clone(),
        compositor,
        shm,
        layer_shell,
        viewporter,
        fractional_scale_manager,
        outputs: Vec::new(),
        surface: None,
    };
    for global in globals.contents().clone_list() {
        if global.interface == WlOutput::interface().name {
            let index = state.outputs.len();
            let output = globals.registry().bind::<WlOutput, _, _>(
                global.name,
                global.version.min(4),
                &qh,
                index,
            );
            state.outputs.push(OutputInfo {
                output: output.clone(),
                name: String::new(),
                logical_x: 0,
                logical_y: 0,
                logical_width: 0,
                logical_height: 0,
                mode_width: 0,
                mode_height: 0,
                scale: 1,
            });
            if let Some(manager) = xdg_output_manager.as_ref() {
                manager.get_xdg_output(&output, &qh, index);
            }
        }
    }
    event_queue
        .roundtrip(&mut state)
        .map_err(|error| format!("reading Wayland output geometry: {error}"))?;
    if xdg_output_manager.is_none() {
        for output in &mut state.outputs {
            output.fill_logical_size_from_mode();
        }
    }
    if state.outputs.iter().all(|output| !output.ready()) {
        let error = "Wayland compositor did not provide usable output geometry".to_string();
        let _ = ready_tx.send(Err(error.clone()));
        return Err(error);
    }
    let _ = ready_tx.send(Ok(()));

    loop {
        while let Ok(command) = rx.try_recv() {
            match command {
                Command::Show {
                    geometry,
                    x_output,
                    content,
                    reply,
                } => {
                    let outcome = map_surface(
                        &connection,
                        &mut event_queue,
                        &mut state,
                        geometry,
                        x_output.as_ref(),
                        content,
                    );
                    active.store(outcome.is_ok(), Ordering::Release);
                    let _ = reply.send(outcome);
                }
                Command::Update { content, reply } => {
                    let outcome = update_surface(&mut state, content);
                    if outcome.is_err() {
                        active.store(false, Ordering::Release);
                    }
                    let _ = reply.send(outcome);
                }
                Command::Hide => {
                    unmap_surface(&mut state);
                    active.store(false, Ordering::Release);
                }
            }
        }

        event_queue
            .dispatch_pending(&mut state)
            .map_err(|error| format!("dispatching Wayland overlay events: {error}"))?;
        connection
            .flush()
            .map_err(|error| format!("flushing Wayland overlay events: {error}"))?;
        if let Some(read_guard) = event_queue.prepare_read() {
            let mut fds = [PollFd::new(
                &connection,
                PollFlags::IN | PollFlags::ERR | PollFlags::HUP,
            )];
            let timeout = Timespec {
                tv_sec: 0,
                tv_nsec: 20_000_000,
            };
            if poll(&mut fds, Some(&timeout)).is_ok_and(|ready| ready > 0) {
                match read_guard.read() {
                    Ok(_) => {}
                    // gamescope's socket wakes the poll with nothing to read; not a failure.
                    Err(wayland_client::backend::WaylandError::Io(error))
                        if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(error) => return Err(format!("reading Wayland overlay events: {error}")),
                }
            }
        }
    }
}

fn map_surface(
    connection: &Connection,
    event_queue: &mut EventQueue<WaylandState>,
    state: &mut WaylandState,
    geometry: OverlayGeometry,
    x_output: Option<&XOutput>,
    content: Content,
) -> Result<(), String> {
    unmap_surface(state);
    let (output_index, local_x, local_y, logical_width, logical_height) =
        map_geometry_to_output(&state.outputs, geometry, x_output, game_space())?;
    let output = state
        .outputs
        .get(output_index)
        .ok_or_else(|| "selected Wayland output disappeared".to_string())?
        .clone();
    let qh = event_queue.handle();
    let surface = state.compositor.create_surface(&qh, ());
    let region: WlRegion = state.compositor.create_region(&qh, ());
    surface.set_input_region(Some(&region));
    region.destroy();
    let layer_surface = state.layer_shell.get_layer_surface(
        &surface,
        Some(&output.output),
        Layer::Overlay,
        state.slot.namespace().into(),
        &qh,
        (),
    );
    let full_output = crate::gamescope::active();
    let (surface_width, surface_height) = if full_output {
        (output.logical_width as i32, output.logical_height as i32)
    } else {
        (logical_width, logical_height)
    };
    let inset = if full_output {
        (local_x, local_y, logical_width, logical_height)
    } else {
        (0, 0, logical_width, logical_height)
    };
    layer_surface.set_anchor(Anchor::Top | Anchor::Left);
    layer_surface.set_exclusive_zone(-1);
    layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
    if full_output {
        layer_surface.set_margin(0, 0, 0, 0);
    } else {
        layer_surface.set_margin(local_y, 0, 0, local_x);
    }
    layer_surface.set_size(surface_width as u32, surface_height as u32);
    let viewport = state
        .viewporter
        .as_ref()
        .map(|viewporter| viewporter.get_viewport(&surface, &qh, ()));
    let fractional_scale = state
        .fractional_scale_manager
        .as_ref()
        .map(|manager| manager.get_fractional_scale(&surface, &qh, ()));
    state.surface = Some(SurfaceState {
        surface: surface.clone(),
        layer_surface,
        viewport,
        fractional_scale,
        logical_width: surface_width,
        logical_height: surface_height,
        inset,
        scale_120: initial_scale_120(&output),
        configured: false,
        content,
        buffers: Vec::new(),
    });
    surface.commit();
    connection
        .flush()
        .map_err(|error| format!("requesting Wayland layer configuration: {error}"))?;
    for _ in 0..4 {
        event_queue
            .roundtrip(state)
            .map_err(|error| format!("configuring Wayland layer surface: {error}"))?;
        if state
            .surface
            .as_ref()
            .is_some_and(|surface| surface.configured)
        {
            break;
        }
    }
    if !state
        .surface
        .as_ref()
        .is_some_and(|surface| surface.configured)
    {
        unmap_surface(state);
        return Err("Wayland compositor did not configure the layer surface".into());
    }
    render_current_surface(state)
}

fn update_surface(state: &mut WaylandState, content: Content) -> Result<(), String> {
    if let Some(surface) = state.surface.as_mut() {
        surface.content = content;
    } else {
        return Err("Wayland layer surface is not visible".into());
    }
    render_current_surface(state)
}

fn render_current_surface(state: &mut WaylandState) -> Result<(), String> {
    let qh = state.qh.clone();
    let surface = state
        .surface
        .as_mut()
        .ok_or_else(|| "Wayland layer surface is not visible".to_string())?;
    let scale = surface.scale_120.max(120) as f64 / 120.0;
    let buffer_width = (surface.logical_width as f64 * scale).ceil().max(1.0) as i32;
    let buffer_height = (surface.logical_height as f64 * scale).ceil().max(1.0) as i32;
    if surface.buffers.is_empty() {
        for index in 0..BUFFER_COUNT {
            surface.buffers.push(create_buffer(
                &state.shm,
                &qh,
                index,
                buffer_width,
                buffer_height,
            )?);
        }
    }
    let slot = surface
        .buffers
        .iter_mut()
        .find(|slot| !slot.busy)
        .ok_or_else(|| "Wayland overlay buffers are still in use".to_string())?;
    match &surface.content {
        Content::Relic(result) => draw_overlay(&slot.image, result, surface.inset, scale)?,
        Content::Notice(notice) => draw_notice(&slot.image, notice, surface.inset, scale)?,
    }
    slot.busy = true;
    if let Some(viewport) = surface.viewport.as_ref() {
        viewport.set_destination(surface.logical_width, surface.logical_height);
    }
    surface.surface.attach(Some(&slot.buffer), 0, 0);
    surface
        .surface
        .damage_buffer(0, 0, buffer_width, buffer_height);
    surface.surface.commit();
    Ok(())
}

fn create_buffer(
    shm: &WlShm,
    qh: &QueueHandle<WaylandState>,
    index: usize,
    width: i32,
    height: i32,
) -> Result<BufferSlot, String> {
    let stride = Format::ARgb32
        .stride_for_width(width as u32)
        .map_err(|error| format!("calculating Wayland overlay stride: {error}"))?;
    let size = i64::from(stride) * i64::from(height);
    let name = CString::new("tennoworth-relic-overlay")
        .map_err(|error| format!("creating Wayland shared-memory name: {error}"))?;
    let fd = memfd_create(name.as_c_str(), MemfdFlags::CLOEXEC)
        .map_err(|error| format!("creating Wayland shared-memory buffer: {error}"))?;
    ftruncate(&fd, size as u64)
        .map_err(|error| format!("sizing Wayland shared-memory buffer: {error}"))?;
    let file = File::from(fd);
    // The memfd has just been sized to the full pool and remains owned by this
    // process for the lifetime of the Cairo mapping.
    let mmap = unsafe { MmapMut::map_mut(&file) }
        .map_err(|error| format!("mapping Wayland shared-memory buffer: {error}"))?;
    let image = ImageSurface::create_for_data(mmap, Format::ARgb32, width, height, stride)
        .map_err(|error| format!("creating Cairo overlay surface: {error}"))?;
    let pool: WlShmPool = shm.create_pool(file.as_fd(), size as i32, qh, ());
    let buffer = pool.create_buffer(
        0,
        width,
        height,
        stride,
        wl_shm::Format::Argb8888,
        qh,
        index,
    );
    pool.destroy();
    Ok(BufferSlot {
        buffer,
        image,
        busy: false,
    })
}

fn unmap_surface(state: &mut WaylandState) {
    if let Some(surface) = state.surface.take() {
        surface.surface.attach(None, 0, 0);
        surface.surface.commit();
        for slot in surface.buffers {
            slot.buffer.destroy();
        }
        if let Some(fractional_scale) = surface.fractional_scale {
            fractional_scale.destroy();
        }
        if let Some(viewport) = surface.viewport {
            viewport.destroy();
        }
        surface.layer_surface.destroy();
        surface.surface.destroy();
    }
}

fn initial_scale_120(output: &OutputInfo) -> u32 {
    if output.logical_width > 0 && output.mode_width > 0 {
        ((output.mode_width as f64 / output.logical_width as f64) * 120.0)
            .round()
            .max(120.0) as u32
    } else {
        output.scale.max(1) as u32 * 120
    }
}

/// Under gamescope, overlay geometry is in the game's own pixels: the resolution
/// set in the game, which gamescope scales to fit its output.
fn game_space() -> Option<(u32, u32)> {
    if !crate::gamescope::active() {
        return None;
    }
    crate::vision::capture::warframe_window_size()
        .filter(|&(width, height)| width > 0 && height > 0)
}

/// Places a rectangle given in game pixels on an output the game is scaled to
/// fit, keeping its aspect ratio and centring it, as gamescope does.
fn fit_game_space(
    geometry: OverlayGeometry,
    (game_width, game_height): (u32, u32),
    output_width: u32,
    output_height: u32,
) -> (i32, i32, i32, i32) {
    let scale = (f64::from(output_width) / f64::from(game_width))
        .min(f64::from(output_height) / f64::from(game_height));
    let offset_x = (f64::from(output_width) - f64::from(game_width) * scale) / 2.0;
    let offset_y = (f64::from(output_height) - f64::from(game_height) * scale) / 2.0;
    (
        (offset_x + f64::from(geometry.x) * scale).round() as i32,
        (offset_y + f64::from(geometry.y) * scale).round() as i32,
        (f64::from(geometry.width) * scale).round().max(1.0) as i32,
        (f64::from(geometry.height) * scale).round().max(1.0) as i32,
    )
}

fn map_geometry_to_output(
    outputs: &[OutputInfo],
    geometry: OverlayGeometry,
    x_output: Option<&XOutput>,
    game_space: Option<(u32, u32)>,
) -> Result<(usize, i32, i32, i32, i32), String> {
    let index = x_output
        .and_then(|x_output| {
            outputs
                .iter()
                .position(|output| output.ready() && output.name == x_output.name)
        })
        .or_else(|| {
            let center_x = geometry.x + geometry.width as i32 / 2;
            let center_y = geometry.y + geometry.height as i32 / 2;
            outputs.iter().position(|output| {
                output.ready()
                    && center_x >= output.logical_x
                    && center_x < output.logical_x + output.logical_width as i32
                    && center_y >= output.logical_y
                    && center_y < output.logical_y + output.logical_height as i32
            })
        })
        .or_else(|| outputs.iter().position(OutputInfo::ready))
        .ok_or_else(|| "no usable Wayland output is available".to_string())?;
    let output = outputs
        .get(index)
        .ok_or_else(|| "selected Wayland output is unavailable".to_string())?;
    let (mut x, mut y, mut width, mut height) = match game_space {
        Some(game) => fit_game_space(geometry, game, output.logical_width, output.logical_height),
        None => logical_geometry(
            geometry,
            x_output.filter(|x_output| x_output.name == output.name),
            output.logical_x,
            output.logical_y,
            output.logical_width,
            output.logical_height,
        ),
    };
    width = width.clamp(1, output.logical_width as i32);
    height = height.clamp(1, output.logical_height as i32);
    x = x.clamp(0, output.logical_width as i32 - width);
    y = y.clamp(0, output.logical_height as i32 - height);
    Ok((index, x, y, width, height))
}

fn logical_geometry(
    geometry: OverlayGeometry,
    x_output: Option<&XOutput>,
    logical_x: i32,
    logical_y: i32,
    logical_width: u32,
    logical_height: u32,
) -> (i32, i32, i32, i32) {
    if let Some(x_output) = x_output.filter(|output| output.width > 0 && output.height > 0) {
        let sx = logical_width as f64 / x_output.width as f64;
        let sy = logical_height as f64 / x_output.height as f64;
        return (
            ((geometry.x - x_output.x) as f64 * sx).round() as i32,
            ((geometry.y - x_output.y) as f64 * sy).round() as i32,
            (geometry.width as f64 * sx).round().max(1.0) as i32,
            (geometry.height as f64 * sy).round().max(1.0) as i32,
        );
    }
    (
        geometry.x - logical_x,
        geometry.y - logical_y,
        geometry.width as i32,
        geometry.height as i32,
    )
}

fn x_output_for_geometry(geometry: OverlayGeometry) -> Option<XOutput> {
    use xcb::{randr, Connection as XConnection, Xid};

    let (connection, screen_index) = XConnection::connect(None).ok()?;
    let screen = connection.get_setup().roots().nth(screen_index as usize)?;
    let resources = connection
        .wait_for_reply(connection.send_request(&randr::GetScreenResourcesCurrent {
            window: screen.root(),
        }))
        .ok()?;
    let center_x = geometry.x + geometry.width as i32 / 2;
    let center_y = geometry.y + geometry.height as i32 / 2;
    let mut candidates = Vec::new();
    for output in resources.outputs() {
        let info = match connection.wait_for_reply(connection.send_request(&randr::GetOutputInfo {
            output: *output,
            config_timestamp: resources.config_timestamp(),
        })) {
            Ok(info) => info,
            Err(_) => continue,
        };
        let crtc = info.crtc();
        if crtc.resource_id() == 0 {
            continue;
        }
        let crtc_info =
            match connection.wait_for_reply(connection.send_request(&randr::GetCrtcInfo {
                crtc,
                config_timestamp: resources.config_timestamp(),
            })) {
                Ok(info) => info,
                Err(_) => continue,
            };
        let candidate = XOutput {
            name: String::from_utf8_lossy(info.name()).into_owned(),
            x: i32::from(crtc_info.x()),
            y: i32::from(crtc_info.y()),
            width: u32::from(crtc_info.width()),
            height: u32::from(crtc_info.height()),
        };
        if candidate.width > 0 && candidate.height > 0 {
            candidates.push(candidate);
        }
    }
    candidates
        .iter()
        .find(|output| {
            center_x >= output.x
                && center_x < output.x + output.width as i32
                && center_y >= output.y
                && center_y < output.y + output.height as i32
        })
        .cloned()
        .or_else(|| {
            candidates.into_iter().max_by_key(|output| {
                intersection_area(
                    geometry,
                    OverlayGeometry {
                        x: output.x,
                        y: output.y,
                        width: output.width,
                        height: output.height,
                    },
                )
            })
        })
}

fn intersection_area(a: OverlayGeometry, b: OverlayGeometry) -> u64 {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width as i32).min(b.x + b.width as i32);
    let bottom = (a.y + a.height as i32).min(b.y + b.height as i32);
    u64::from((right - left).max(0) as u32) * u64::from((bottom - top).max(0) as u32)
}

fn draw_overlay(
    image: &ImageSurface,
    result: &RelicOverlayResult,
    (inset_x, inset_y, logical_width, logical_height): (i32, i32, i32, i32),
    buffer_scale: f64,
) -> Result<(), String> {
    let context =
        Context::new(image).map_err(|error| format!("creating Cairo overlay context: {error}"))?;
    context.scale(buffer_scale, buffer_scale);
    context.set_operator(Operator::Source);
    context.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    context
        .paint()
        .map_err(|error| format!("clearing Cairo overlay surface: {error}"))?;
    context.translate(f64::from(inset_x), f64::from(inset_y));
    context.set_operator(Operator::Over);
    for slot in &result.slots {
        let box_x = slot.box_.x * logical_width as f64;
        let box_y = slot.box_.y * logical_height as f64 + 8.0;
        let box_width = slot.box_.width * logical_width as f64;
        let card_width = (250.0 * result.scale).min((box_width - 16.0).max(80.0));
        let card_height = (if slot.confidence < crate::overlay::RECOMMENDATION_CONFIDENCE {
            78.0
        } else {
            66.0
        }) * result.scale;
        let x = box_x + (box_width - card_width) / 2.0;
        let y = box_y;
        let (border, dashed) = card_edge(slot.best_platinum, slot.confidence);
        rounded_rectangle(&context, x, y, card_width, card_height, 7.0);
        REWARD_SURFACE.set_source(&context);
        context.fill_preserve().map_err(cairo_error)?;
        border.set_source(&context);
        context.set_line_width(1.0);
        if dashed {
            context.set_dash(&[3.0, 2.0], 0.0);
        }
        context.stroke().map_err(cairo_error)?;
        context.set_dash(&[], 0.0);

        if slot.best_platinum || (slot.best_ducats && !slot.best_platinum) {
            let label = if slot.best_platinum {
                "BEST PLAT"
            } else {
                "BEST DUCATS"
            };
            // The plat pick is the one worth taking; ducats are ink.
            let flag = if slot.best_platinum {
                REWARD_GOOD
            } else {
                REWARD_FG
            };
            rounded_rectangle(&context, x + card_width - 62.0, y - 9.0, 58.0, 17.0, 4.0);
            flag.set_source(&context);
            context.fill().map_err(cairo_error)?;
            draw_text(
                &context,
                label,
                x + card_width - 58.0,
                y + 2.0,
                9.0,
                FontWeight::Bold,
                52.0,
                REWARD_ON_FLAG.rgb(),
                true,
            )?;
        }

        let name = slot.name.as_deref().unwrap_or(&slot.raw_text);
        draw_text(
            &context,
            name,
            x + 11.0,
            y + 19.0 * result.scale,
            12.0 * result.scale,
            FontWeight::Bold,
            card_width - 66.0,
            REWARD_FG.rgb(),
            false,
        )?;
        let price = slot.live_platinum.or(slot.cached_platinum);
        draw_text(
            &context,
            &price.map_or_else(|| "-".into(), |value| format!("{value}p")),
            x + 11.0,
            y + 47.0 * result.scale,
            22.0 * result.scale,
            FontWeight::Bold,
            56.0,
            REWARD_FG.rgb(),
            true,
        )?;
        let facts = format!(
            "{}   {}   {}",
            slot.ducats
                .map_or_else(|| "-d".into(), |value| format!("{value}d")),
            slot.owned
                .map_or_else(|| "own -".into(), |value| format!("own {value}")),
            if slot.live_platinum.is_some() {
                "live"
            } else {
                "cached"
            }
        );
        draw_text(
            &context,
            &facts,
            x + 70.0,
            y + 43.0 * result.scale,
            10.0 * result.scale,
            FontWeight::Normal,
            card_width - 80.0,
            REWARD_MUTED.rgb(),
            true,
        )?;
        if slot.confidence < crate::overlay::RECOMMENDATION_CONFIDENCE {
            draw_text(
                &context,
                &format!("check name · {:.0}%", slot.confidence * 100.0),
                x + 11.0,
                y + 64.0 * result.scale,
                9.0 * result.scale,
                FontWeight::Normal,
                card_width - 22.0,
                REWARD_WARNING.rgb(),
                true,
            )?;
        }
    }
    image.flush();
    Ok(())
}

/// The in-game notice: one card filling its surface. Layout mirrors the webview
/// card - title, evidence line, optional hint, each on one line and ellipsized
/// rather than wrapped, because the surface is sized before the text is known.
fn draw_notice(
    image: &ImageSurface,
    notice: &GameNotice,
    (inset_x, inset_y, logical_width, logical_height): (i32, i32, i32, i32),
    buffer_scale: f64,
) -> Result<(), String> {
    let context =
        Context::new(image).map_err(|error| format!("creating Cairo notice context: {error}"))?;
    // Laid out on a card NOTICE_HEIGHT units tall, scaled to the surface, so a
    // large game window gets a proportionally larger card.
    let units = (f64::from(logical_height) / crate::overlay::notice::NOTICE_HEIGHT).max(0.5);
    context.scale(buffer_scale, buffer_scale);
    context.translate(f64::from(inset_x), f64::from(inset_y));
    context.scale(units, units);
    context.set_operator(Operator::Source);
    context.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    context
        .paint()
        .map_err(|error| format!("clearing Cairo notice surface: {error}"))?;
    context.set_operator(Operator::Over);
    let width = f64::from(logical_width) / units - 2.0;
    let height = crate::overlay::notice::NOTICE_HEIGHT - 2.0;
    rounded_rectangle(&context, 1.0, 1.0, width, height, 7.0);
    REWARD_SURFACE.set_source(&context);
    context.fill_preserve().map_err(cairo_error)?;
    REWARD_BORDER.set_source(&context);
    context.set_line_width(1.0);
    context.stroke().map_err(cairo_error)?;
    // The 3px edge marks a notice that asks for an action (design-system.md).
    REWARD_FG.set_source(&context);
    context.rectangle(1.0, 1.0, 3.0, height);
    context.fill().map_err(cairo_error)?;
    let text_width = width - 30.0;
    draw_text(
        &context,
        &notice.title,
        16.0,
        22.0,
        11.0,
        FontWeight::Bold,
        text_width,
        REWARD_MUTED.rgb(),
        true,
    )?;
    draw_text(
        &context,
        &notice.detail,
        16.0,
        46.0,
        15.0,
        FontWeight::Bold,
        text_width,
        REWARD_FG.rgb(),
        false,
    )?;
    if let Some(hint) = notice.hint.as_deref() {
        draw_text(
            &context,
            hint,
            16.0,
            70.0,
            12.0,
            FontWeight::Normal,
            text_width,
            REWARD_FG.rgb(),
            false,
        )?;
    }
    image.flush();
    Ok(())
}

/// A colour as the web overlay writes it: 8-bit channels with alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rgba(u8, u8, u8, u8);

impl Rgba {
    fn rgb(self) -> (f64, f64, f64) {
        (
            f64::from(self.0) / 255.0,
            f64::from(self.1) / 255.0,
            f64::from(self.2) / 255.0,
        )
    }

    fn set_source(self, context: &Context) {
        let (red, green, blue) = self.rgb();
        context.set_source_rgba(red, green, blue, f64::from(self.3) / 255.0);
    }
}

// The web overlay's `--reward-*` tokens (`html.relic-overlay-surface` in
// app.css). This card is drawn by hand where the webview overlay cannot be
// shown; tests/fixtures/reward-palette.json pins both sides.
const REWARD_SURFACE: Rgba = Rgba(0x1e, 0x19, 0x13, 0xf2);
const REWARD_FG: Rgba = Rgba(0xd3, 0xc7, 0xa6, 0xff);
const REWARD_MUTED: Rgba = Rgba(0xa3, 0x97, 0x7a, 0xff);
const REWARD_BORDER: Rgba = Rgba(0x87, 0x77, 0x5b, 0xff);
const REWARD_GOOD: Rgba = Rgba(0x84, 0xae, 0x85, 0xff);
const REWARD_WARNING: Rgba = Rgba(0xe0, 0xb0, 0x40, 0xff);
const REWARD_ON_FLAG: Rgba = Rgba(0x1e, 0x19, 0x13, 0xff);

/// A reward card's edge colour and whether it is dashed. A read the app is not
/// sure of is a caution even on the best pick, so low confidence wins; the
/// webview card applies the same order (tests/fixtures/reward-card-edge.json).
fn card_edge(best_platinum: bool, confidence: f64) -> (Rgba, bool) {
    if confidence < crate::overlay::RECOMMENDATION_CONFIDENCE {
        (REWARD_WARNING, true)
    } else if best_platinum {
        (REWARD_GOOD, false)
    } else {
        (REWARD_BORDER, false)
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "text drawing parameters are the renderer's compact style contract"
)]
fn draw_text(
    context: &Context,
    text: &str,
    x: f64,
    y: f64,
    size: f64,
    weight: FontWeight,
    max_width: f64,
    color: (f64, f64, f64),
    monospace: bool,
) -> Result<(), String> {
    context.select_font_face(
        if monospace { "Monospace" } else { "Sans" },
        FontSlant::Normal,
        weight,
    );
    context.set_font_size(size);
    context.set_source_rgb(color.0, color.1, color.2);
    let fitted = ellipsize(context, text, max_width)?;
    context.move_to(x, y);
    context.show_text(&fitted).map_err(cairo_error)
}

fn ellipsize(context: &Context, text: &str, max_width: f64) -> Result<String, String> {
    if context.text_extents(text).map_err(cairo_error)?.width() <= max_width {
        return Ok(text.into());
    }
    let mut fitted = text.to_string();
    while !fitted.is_empty() {
        fitted.pop();
        let candidate = format!("{}…", fitted.trim_end());
        if context
            .text_extents(&candidate)
            .map_err(cairo_error)?
            .width()
            <= max_width
        {
            return Ok(candidate);
        }
    }
    Ok("…".into())
}

fn rounded_rectangle(context: &Context, x: f64, y: f64, width: f64, height: f64, radius: f64) {
    let radius = radius.min(width / 2.0).min(height / 2.0);
    context.new_sub_path();
    context.arc(
        x + width - radius,
        y + radius,
        radius,
        -std::f64::consts::FRAC_PI_2,
        0.0,
    );
    context.arc(
        x + width - radius,
        y + height - radius,
        radius,
        0.0,
        std::f64::consts::FRAC_PI_2,
    );
    context.arc(
        x + radius,
        y + height - radius,
        radius,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    context.arc(
        x + radius,
        y + radius,
        radius,
        std::f64::consts::PI,
        std::f64::consts::PI * 1.5,
    );
    context.close_path();
}

fn cairo_error(error: cairo::Error) -> String {
    format!("rendering native Wayland overlay: {error}")
}

impl Dispatch<WlRegistry, GlobalListContents> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlOutput, usize> for WaylandState {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            wl_output::Event::Name { name } => output.name = name,
            // Overridden by xdg-output's logical position where it exists.
            wl_output::Event::Geometry { x, y, .. } => {
                output.logical_x = x;
                output.logical_y = y;
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) && width > 0 && height > 0 => {
                output.mode_width = width as u32;
                output.mode_height = height as u32;
            }
            wl_output::Event::Scale { factor } => output.scale = factor.max(1),
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputV1, usize> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                output.logical_x = x;
                output.logical_y = y;
            }
            zxdg_output_v1::Event::LogicalSize { width, height } if width > 0 && height > 0 => {
                output.logical_width = width as u32;
                output.logical_height = height as u32;
            }
            zxdg_output_v1::Event::Name { name } if output.name.is_empty() => output.name = name,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        layer_surface: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer_surface.ack_configure(serial);
                if let Some(surface) = state.surface.as_mut() {
                    surface.configured = true;
                }
            }
            zwlr_layer_surface_v1::Event::Closed => unmap_surface(state),
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            if let Some(surface) = state.surface.as_mut() {
                surface.scale_120 = scale.max(120);
            }
        }
    }
}

impl Dispatch<WlBuffer, usize> for WaylandState {
    fn event(
        state: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            if let Some(slot) = state
                .surface
                .as_mut()
                .and_then(|surface| surface.buffers.get_mut(*index))
            {
                slot.busy = false;
            }
        }
    }
}

delegate_noop!(WaylandState: ignore WlCompositor);
delegate_noop!(WaylandState: ignore WlShm);
delegate_noop!(WaylandState: ignore WlShmPool);
delegate_noop!(WaylandState: ignore WlSurface);
delegate_noop!(WaylandState: ignore WlRegion);
delegate_noop!(WaylandState: ignore ZwlrLayerShellV1);
delegate_noop!(WaylandState: ignore ZxdgOutputManagerV1);
delegate_noop!(WaylandState: ignore WpViewporter);
delegate_noop!(WaylandState: ignore WpViewport);
delegate_noop!(WaylandState: ignore WpFractionalScaleManagerV1);

#[cfg(test)]
mod tests {
    #[test]
    fn an_output_without_xdg_output_takes_its_logical_size_from_the_mode() {
        assert_eq!(super::logical_size_from_mode(1280, 800, 1), (1280, 800));
        assert_eq!(super::logical_size_from_mode(2560, 1600, 2), (1280, 800));
        assert_eq!(super::logical_size_from_mode(1280, 800, 0), (1280, 800));
        assert_eq!(super::logical_size_from_mode(0, 0, 1), (0, 0));
    }

    use super::*;

    #[test]
    fn the_card_draws_the_web_overlay_palette() {
        let fixture: std::collections::BTreeMap<String, String> = serde_json::from_str(
            include_str!("../../../../../tests/fixtures/reward-palette.json"),
        )
        .unwrap();
        let hex = |Rgba(r, g, b, a): Rgba| {
            if a == 0xff {
                format!("#{r:02x}{g:02x}{b:02x}")
            } else {
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
            }
        };
        let drawn = std::collections::BTreeMap::from([
            ("surface".to_string(), hex(REWARD_SURFACE)),
            ("fg".to_string(), hex(REWARD_FG)),
            ("muted".to_string(), hex(REWARD_MUTED)),
            ("border".to_string(), hex(REWARD_BORDER)),
            ("good".to_string(), hex(REWARD_GOOD)),
            ("warning".to_string(), hex(REWARD_WARNING)),
            ("on-flag".to_string(), hex(REWARD_ON_FLAG)),
        ]);
        assert_eq!(drawn, fixture);
    }

    #[test]
    fn the_card_edge_matches_the_web_overlay() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/reward-card-edge.json"
        ))
        .unwrap();
        for case in cases {
            let (colour, dashed) = card_edge(
                case["best_platinum"].as_bool().unwrap(),
                case["confidence"].as_f64().unwrap(),
            );
            let role = match colour {
                c if c == REWARD_WARNING => "warning",
                c if c == REWARD_GOOD => "good",
                c if c == REWARD_BORDER => "border",
                _ => "other",
            };
            assert_eq!(role, case["edge"].as_str().unwrap(), "{case}");
            assert_eq!(dashed, case["dashed"].as_bool().unwrap(), "{case}");
        }
    }

    #[test]
    fn intersection_uses_only_the_overlapping_area() {
        assert_eq!(
            intersection_area(
                OverlayGeometry {
                    x: 10,
                    y: 10,
                    width: 20,
                    height: 20
                },
                OverlayGeometry {
                    x: 20,
                    y: 0,
                    width: 20,
                    height: 20
                },
            ),
            100
        );
        assert_eq!(
            intersection_area(
                OverlayGeometry {
                    x: 0,
                    y: 0,
                    width: 10,
                    height: 10
                },
                OverlayGeometry {
                    x: 20,
                    y: 20,
                    width: 10,
                    height: 10
                },
            ),
            0
        );
    }

    #[test]
    fn xwayland_pixels_map_to_fractional_wayland_coordinates() {
        let x_output = XOutput {
            name: "DP-3".into(),
            x: 2560,
            y: 0,
            width: 2560,
            height: 1440,
        };
        assert_eq!(
            logical_geometry(
                OverlayGeometry {
                    x: 3200,
                    y: 360,
                    width: 1280,
                    height: 180,
                },
                Some(&x_output),
                1707,
                0,
                1707,
                960,
            ),
            (427, 240, 854, 120)
        );
    }

    #[test]
    fn native_renderer_draws_the_shared_overlay_fixture_on_transparency() {
        let result: RelicOverlayResult = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/relic-ocr/result.json"
        ))
        .expect("shared overlay result fixture should deserialize");
        let mut image = ImageSurface::create(Format::ARgb32, 1000, 150)
            .expect("test image surface should be created");
        draw_overlay(&image, &result, (0, 0, 1000, 150), 1.0)
            .expect("shared overlay fixture should render");
        let pixels = image.data().expect("rendered pixels should be readable");
        assert!(pixels.iter().any(|channel| *channel != 0));
        assert_eq!(&pixels[..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn game_pixels_fit_the_output_like_gamescope_scales_the_game() {
        let band = OverlayGeometry {
            x: 100,
            y: 200,
            width: 400,
            height: 100,
        };
        // Same aspect: a plain scale.
        assert_eq!(
            fit_game_space(band, (640, 400), 1280, 800),
            (200, 400, 800, 200)
        );
        // 16:9 game on a 16:10 output: letterboxed, bars of 40 top and bottom.
        assert_eq!(
            fit_game_space(band, (1280, 720), 1280, 800),
            (100, 240, 400, 100)
        );
        // 4:3 game: pillarboxed, bars of 106.67 at the sides.
        assert_eq!(
            fit_game_space(band, (1024, 768), 1280, 800),
            (211, 208, 417, 104)
        );
    }

    /// Smallest x and y of any drawn pixel.
    fn drawn_origin(image: &mut ImageSurface) -> (usize, usize) {
        let stride = image.stride() as usize;
        let width = image.width() as usize;
        let pixels = image.data().expect("rendered pixels should be readable");
        let mut origin = (usize::MAX, usize::MAX);
        for (row, line) in pixels.chunks(stride).enumerate() {
            for column in 0..width {
                if line[column * 4..column * 4 + 4]
                    .iter()
                    .any(|channel| *channel != 0)
                {
                    origin = (origin.0.min(column), origin.1.min(row));
                }
            }
        }
        origin
    }

    // gamescope draws layer surfaces at the output's corner whatever the
    // margins say, so there the card is drawn at its offset instead.
    #[test]
    fn a_full_output_surface_draws_the_cards_at_their_offset() {
        let result: RelicOverlayResult = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/relic-ocr/result.json"
        ))
        .expect("shared overlay result fixture should deserialize");
        let mut alone = ImageSurface::create(Format::ARgb32, 1000, 150).expect("surface");
        draw_overlay(&alone, &result, (0, 0, 1000, 150), 1.0).expect("render");
        let mut inset = ImageSurface::create(Format::ARgb32, 1600, 400).expect("surface");
        draw_overlay(&inset, &result, (300, 200, 1000, 150), 1.0).expect("render");
        let (x, y) = drawn_origin(&mut alone);
        assert_eq!(drawn_origin(&mut inset), (x + 300, y + 200));
    }
}
