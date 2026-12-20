//! MPT3D Native Viewer: streams an `.mpt` tileset (LiDAR points and/or meshes) through
//! `mpt-runtime` LOD selection and draws it with `rendering-engine`, with an egui UI.
//!
//! Usage: `mpt-viewer [path/to/tileset.json]`
//! (defaults to `%USERPROFILE%\Downloads\waikato-scene\tileset.json`).

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use mpt_format::{decode::decode_tile, tileset::Tileset, Bounds, Layer, MeshLayer, PointLayer, Tile};
use mpt_runtime::lod::{Camera, Options, Runtime};
use rendering_engine::{
    oct_decode, BoundingBox, EngineeringVertex, FeatureType, Material as RenderMaterial, MeshData,
    PointVertex, WgpuRenderer,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowAttributes},
};

const FOV_Y_DEG: f32 = 45.0;

// ---------------------------------------------------------------------------------------------
// Point colouring
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ColorMode {
    Rgb,
    Classification,
    Elevation,
    Intensity,
}

impl ColorMode {
    const ALL: [ColorMode; 4] = [ColorMode::Rgb, ColorMode::Classification, ColorMode::Elevation, ColorMode::Intensity];
    fn label(self) -> &'static str {
        match self {
            ColorMode::Rgb => "RGB",
            ColorMode::Classification => "Classification",
            ColorMode::Elevation => "Elevation",
            ColorMode::Intensity => "Intensity",
        }
    }
}

/// ASPRS LAS classes shown in the legend: (code, name, colour).
const CLASSES: &[(u8, &str, [u8; 3])] = &[
    (1, "Unclassified", [170, 170, 170]),
    (2, "Ground", [166, 120, 74]),
    (3, "Low vegetation", [160, 214, 100]),
    (4, "Medium vegetation", [84, 176, 72]),
    (5, "High vegetation", [32, 118, 52]),
    (6, "Building", [232, 112, 84]),
    (7, "Noise", [255, 0, 200]),
    (9, "Water", [64, 140, 230]),
    (17, "Bridge", [240, 200, 80]),
];

fn class_color(c: u8) -> [u8; 3] {
    CLASSES.iter().find(|(k, _, _)| *k == c).map(|(_, _, rgb)| *rgb).unwrap_or([200, 200, 200])
}

/// Five-stop blue→cyan→green→yellow→red ramp, t in [0,1].
fn ramp(t: f32) -> [u8; 3] {
    const S: [[f32; 3]; 5] = [[0.17, 0.25, 0.69], [0.0, 0.66, 0.83], [0.33, 0.78, 0.33], [0.98, 0.84, 0.25], [0.86, 0.2, 0.18]];
    let t = t.clamp(0.0, 1.0) * 4.0;
    let i = (t.floor() as usize).min(3);
    let f = t - i as f32;
    let c: [f32; 3] = std::array::from_fn(|k| S[i][k] + (S[i + 1][k] - S[i][k]) * f);
    c.map(|v| (v * 255.0) as u8)
}

fn point_vertices(pl: &PointLayer, mode: ColorMode, height_range: (f64, f64), skip_ground: bool) -> Vec<PointVertex> {
    let max_int = pl.intensity.as_ref().and_then(|v| v.iter().copied().max()).unwrap_or(1).max(1) as f32;
    let (h0, h1) = height_range;
    let span = (h1 - h0).max(1e-6);
    pl.positions
        .iter()
        .enumerate()
        .filter(|(i, _)| !(skip_ground && pl.classification.as_ref().is_some_and(|c| c[*i] == 2)))
        .map(|(i, q)| {
            let p = pl.bounds.dequantize(*q);
            let elev = || ramp(((p[1] - h0) / span) as f32);
            let rgb = match mode {
                ColorMode::Rgb => pl.colors.as_ref().map(|c| c[i]).unwrap_or_else(|| {
                    pl.classification.as_ref().map(|c| class_color(c[i])).unwrap_or_else(elev)
                }),
                ColorMode::Classification => pl.classification.as_ref().map(|c| class_color(c[i])).unwrap_or_else(elev),
                ColorMode::Elevation => elev(),
                ColorMode::Intensity => pl
                    .intensity
                    .as_ref()
                    .map(|v| {
                        let g = ((v[i] as f32 / max_int).sqrt() * 255.0) as u8;
                        [g, g, g]
                    })
                    .unwrap_or_else(elev),
            };
            PointVertex { position: [p[0] as f32, p[1] as f32, p[2] as f32], color: [rgb[0], rgb[1], rgb[2], 255] }
        })
        .collect()
}

fn convert_mesh_layer(mesh_layer: &MeshLayer) -> MeshData {
    let n = mesh_layer.positions.len();
    let mut vertices = Vec::with_capacity(n);
    let mut bbox = BoundingBox::new();
    for i in 0..n {
        let p = mesh_layer.bounds.dequantize(mesh_layer.positions[i]);
        let pos = [p[0] as f32, p[1] as f32, p[2] as f32];
        bbox.expand(pos);
        let normal = mesh_layer.normals.as_ref().map(|v| oct_decode(v[i])).unwrap_or([0.0, 1.0, 0.0]);
        let uv = mesh_layer.uvs.as_ref().map(|u| u.get(i)).unwrap_or([0.0, 0.0]);
        let color = mesh_layer
            .colors
            .as_ref()
            .map(|c| c[i].map(|v| v as f32 / 255.0))
            .unwrap_or([0.85, 0.85, 0.85, 1.0]);
        let fid = mesh_layer.feature_ids.as_ref().map(|f| f[i]).unwrap_or(0);
        vertices.push(EngineeringVertex::new(pos, normal, uv, color, fid, 1, 0));
    }
    let material = mesh_layer.materials.first().cloned().unwrap_or_default();
    // walls that are there for their properties only: their relief is drawn
    let shown = |m: u32| mesh_layer.materials.get(m as usize).map_or(true, |m| m.alpha_mode != mpt_format::AlphaMode::Mask || m.base_color[3] >= m.alpha_cutoff);
    let indices = if mesh_layer.groups.iter().all(|g| shown(g.material)) {
        mesh_layer.indices.clone()
    } else {
        mesh_layer.groups.iter().filter(|g| shown(g.material)).flat_map(|g| &mesh_layer.indices[g.start as usize..(g.start + g.count) as usize]).copied().collect()
    };
    MeshData {
        vertices,
        indices,
        material: RenderMaterial {
            base_color: material.base_color,
            metallic: material.metallic,
            roughness: material.roughness,
            ..Default::default()
        },
        bounds: bbox,
        feature_type: FeatureType::Building,
    }
}

// ---------------------------------------------------------------------------------------------
// Orbit camera
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct OrbitCamera {
    target: Vec3,
    yaw: f32,
    /// Elevation angle above the horizon (radians, positive = looking down).
    pitch: f32,
    distance: f32,
}

impl OrbitCamera {
    fn framing(b: &Bounds) -> Self {
        let min = Vec3::new(b.min[0] as f32, b.min[1] as f32, b.min[2] as f32);
        let max = Vec3::new(b.max[0] as f32, b.max[1] as f32, b.max[2] as f32);
        let radius = ((max - min).length() * 0.5).max(1.0);
        let fit = radius / (FOV_Y_DEG.to_radians() * 0.5).tan();
        Self { target: (min + max) * 0.5, yaw: 0.6, pitch: 0.65, distance: fit * 1.05 }
    }

    fn eye(&self) -> Vec3 {
        self.target
            + self.distance
                * Vec3::new(self.pitch.cos() * self.yaw.sin(), self.pitch.sin(), self.pitch.cos() * self.yaw.cos())
    }

    fn view_proj(&self, aspect: f32, scene_radius: f32) -> Mat4 {
        let far = (self.distance + scene_radius * 4.0).max(100.0);
        let near = (far / 20000.0).max(0.05);
        let view = Mat4::look_at_rh(self.eye(), self.target, Vec3::Y);
        let proj = Mat4::perspective_rh(FOV_Y_DEG.to_radians(), aspect, near, far);
        proj * view
    }

    /// Pan the target in the ground plane by a screen-space delta (pixels).
    fn pan(&mut self, dx: f32, dy: f32, viewport_h: f32) {
        let scale = 2.0 * self.distance * (FOV_Y_DEG.to_radians() * 0.5).tan() / viewport_h.max(1.0);
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
        let forward = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        self.target += (-dx * right + dy * forward) * scale;
    }
}

// ---------------------------------------------------------------------------------------------
// GPU state
// ---------------------------------------------------------------------------------------------

struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: WgpuRenderer,
    depth_view: wgpu::TextureView,
    egui_renderer: egui_wgpu::Renderer,
    adapter_name: String,
}

struct UiState {
    show_panel: bool,
    show_help: bool,
    color_mode: ColorMode,
    point_size: f32,
    show_points: bool,
    show_meshes: bool,
    background: [f32; 3],
    auto_rotate: bool,
    /// Runtime screen-space error in pixels (higher = coarser, faster).
    detail_sse: f32,
    /// Max points drawn per frame, in millions.
    point_budget_m: f32,
    /// Hide class-2 ground points where the terrain mesh already covers the ground.
    hide_ground_points: bool,
    /// Thin the point cloud while the camera moves.
    adaptive: bool,
}

struct ViewerApp {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,

    tileset_path: PathBuf,
    tileset: Option<Tileset>,
    runtime: Option<Runtime>,
    load_error: Option<String>,
    /// Decoded tiles kept on the CPU so points can be recoloured without re-reading files.
    tiles: HashMap<u32, Tile>,
    visible: HashSet<u32>,
    height_range: (f64, f64),
    scene_radius: f32,
    recolor_pending: bool,

    camera: OrbitCamera,
    home_camera: OrbitCamera,
    left_down: bool,
    right_down: bool,
    last_cursor: Option<(f64, f64)>,

    ui: UiState,
    /// Points per loaded tile (after ground filtering), for the draw budget.
    tile_points: HashMap<u32, u64>,
    /// Tiles actually drawn after the budget, and their point total.
    drawn: Vec<u32>,
    drawn_points: u64,
    last_input: Instant,
    /// True while tiles are still loading or the view is animating.
    busy: bool,
    update_ms: f32,
    render_ms: f32,
    last_frame: Instant,
    frame_times: VecDeque<f32>,
    log: VecDeque<String>,
}

impl ViewerApp {
    fn new(tileset_path: PathBuf) -> Self {
        let cam = OrbitCamera { target: Vec3::ZERO, yaw: 0.6, pitch: 0.65, distance: 500.0 };
        Self {
            window: None,
            gpu: None,
            egui_ctx: egui::Context::default(),
            egui_state: None,
            tileset_path,
            tileset: None,
            runtime: None,
            load_error: None,
            tiles: HashMap::new(),
            visible: HashSet::new(),
            height_range: (0.0, 1.0),
            scene_radius: 500.0,
            recolor_pending: false,
            camera: cam,
            home_camera: cam,
            left_down: false,
            right_down: false,
            last_cursor: None,
            ui: UiState {
                show_panel: true,
                show_help: false,
                color_mode: ColorMode::Rgb,
                point_size: 2.0,
                show_points: true,
                show_meshes: true,
                background: [0.02, 0.025, 0.035],
                auto_rotate: false,
                detail_sse: 3.0,
                point_budget_m: 6.0,
                hide_ground_points: true,
                adaptive: true,
            },
            tile_points: HashMap::new(),
            drawn: Vec::new(),
            drawn_points: 0,
            last_input: Instant::now(),
            busy: true,
            update_ms: 0.0,
            render_ms: 0.0,
            last_frame: Instant::now(),
            frame_times: VecDeque::new(),
            log: VecDeque::new(),
        }
    }

    fn log(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        println!("{msg}");
        self.log.push_back(msg);
        while self.log.len() > 8 {
            self.log.pop_front();
        }
    }

    fn load_tileset(&mut self) {
        let result = (|| -> Result<Tileset> {
            let json = std::fs::read_to_string(&self.tileset_path)
                .with_context(|| format!("reading {}", self.tileset_path.display()))?;
            serde_json::from_str(&json).context("parsing tileset.json")
        })();
        match result {
            Ok(ts) => {
                let b = ts.root.bounds;
                self.height_range = (b.min[1], b.max[1]);
                self.scene_radius = {
                    let d: [f64; 3] = std::array::from_fn(|a| b.max[a] - b.min[a]);
                    ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() * 0.5) as f32
                };
                self.camera = OrbitCamera::framing(&b);
                self.home_camera = self.camera;
                self.runtime = Some(Runtime::new(
                    &ts,
                    Options { max_screen_error: 2.0, budget_bytes: 768_000_000, max_concurrent: 8 },
                ));
                let msg = format!("Opened tileset '{}' ({}, {} tiles)", ts.name, ts.kind, self.runtime.as_ref().unwrap().len());
                self.tileset = Some(ts);
                self.log(msg);
            }
            Err(e) => {
                let msg = format!("Could not open tileset: {e:#}");
                eprintln!("{msg}");
                self.load_error = Some(msg);
            }
        }
    }

    fn init_gpu(&mut self, window: Arc<Window>) -> Result<()> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(()); // retried from Resized once the window has a size
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::all(), ..Default::default() });
        let surface = instance.create_surface(window.clone()).context("creating surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .context("no GPU adapter")?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("Viewer Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))?;
        let device = Arc::new(device);
        let queue = Arc::new(queue);

        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let renderer_config = rendering_engine::RendererConfig {
            width: size.width,
            height: size.height,
            sample_count: 1,
            vsync: true,
            enable_shadows: false,
            enable_pbr: false,
        };
        let mut renderer = pollster::block_on(WgpuRenderer::new_with_device(renderer_config, device.clone(), queue, format))?;
        renderer.resize((size.width, size.height));
        let depth_view = renderer.create_depth_texture(size.width, size.height);
        let egui_renderer = egui_wgpu::Renderer::new(&device, format, None, 1, false);

        let info = adapter.get_info();
        let adapter_name = format!("{} ({:?})", info.name, info.backend);
        self.log(format!("GPU: {adapter_name}, surface {format:?}"));
        self.gpu = Some(Gpu { surface, config, renderer, depth_view, egui_renderer, adapter_name });
        // Anything decoded before the GPU existed gets uploaded now.
        let ids: Vec<u32> = self.tiles.keys().copied().collect();
        for id in ids {
            self.upload_tile(id);
        }
        Ok(())
    }

    fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        if let Some(gpu) = &mut self.gpu {
            gpu.config.width = w;
            gpu.config.height = h;
            gpu.surface.configure(&gpu.renderer.device, &gpu.config);
            gpu.renderer.resize((w, h));
            gpu.depth_view = gpu.renderer.create_depth_texture(w, h);
        } else if let Some(window) = self.window.clone() {
            if let Err(e) = self.init_gpu(window) {
                self.load_error = Some(format!("GPU init failed: {e:#}"));
            }
        }
    }

    fn aspect(&self) -> f32 {
        self.gpu.as_ref().map(|g| g.config.width as f32 / g.config.height.max(1) as f32).unwrap_or(16.0 / 9.0)
    }

    fn runtime_camera(&self) -> Camera {
        let vp = self.camera.view_proj(self.aspect(), self.scene_radius);
        let cols = vp.to_cols_array();
        let eye = self.camera.eye();
        let h = self.gpu.as_ref().map(|g| g.config.height as f64).unwrap_or(1080.0);
        Camera::perspective(cols.map(|v| v as f64), [eye.x as f64, eye.y as f64, eye.z as f64], h, (FOV_Y_DEG as f64).to_radians())
    }

    /// Decode one tile from disk and keep it on the CPU.
    fn read_tile(&self, id: u32) -> Result<(Tile, u64)> {
        let runtime = self.runtime.as_ref().context("no runtime")?;
        let rel = runtime.content(id).context("tile has no content")?;
        let path = self.tileset_path.parent().unwrap_or(Path::new(".")).join(rel);
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let tile = decode_tile(&bytes).map_err(|e| anyhow::anyhow!("decoding {}: {e:?}", path.display()))?;
        Ok((tile, bytes.len() as u64))
    }

    /// (Re)upload a decoded tile's layers to the GPU as group `id`.
    fn upload_tile(&mut self, id: u32) {
        let (Some(gpu), Some(tile)) = (self.gpu.as_mut(), self.tiles.get(&id)) else { return };
        gpu.renderer.remove_group(id);
        let mut n_points = 0u64;
        for layer in &tile.layers {
            match layer {
                Layer::Points(pl) => {
                    let verts = point_vertices(pl, self.ui.color_mode, self.height_range, self.ui.hide_ground_points);
                    n_points += verts.len() as u64;
                    gpu.renderer.add_points(id, &verts);
                }
                Layer::Mesh(ml) => {
                    if let Err(e) = gpu.renderer.add_mesh_to_group(id, convert_mesh_layer(ml)) {
                        eprintln!("tile {id}: mesh upload failed: {e:?}");
                    }
                }
            }
        }
        self.tile_points.insert(id, n_points);
    }

    fn update(&mut self) {
        let t0 = Instant::now();
        let camera = self.runtime_camera();
        let Some(runtime) = self.runtime.as_mut() else { return };
        runtime.options.max_screen_error = self.ui.detail_sse as f64;
        let update = runtime.update(&camera);
        let loading = !update.load.is_empty() || runtime.stats().in_flight > 0;

        for &id in &update.evict {
            self.tiles.remove(&id);
            self.tile_points.remove(&id);
            if let Some(gpu) = &mut self.gpu {
                gpu.renderer.remove_group(id);
            }
        }
        for &id in &update.load {
            match self.read_tile(id) {
                Ok((tile, bytes)) => {
                    let (pts, tris) = tile.layers.iter().fold((0usize, 0usize), |(p, t), l| match l {
                        Layer::Points(pl) => (p + pl.positions.len(), t),
                        Layer::Mesh(ml) => (p, t + ml.indices.len() / 3),
                    });
                    let name = self.runtime.as_ref().and_then(|r| r.content(id)).unwrap_or("?").to_string();
                    self.tiles.insert(id, tile);
                    self.upload_tile(id);
                    if let Some(r) = self.runtime.as_mut() {
                        r.tile_loaded(id, bytes);
                    }
                    self.log(format!("Loaded {name}: {pts} points, {tris} triangles"));
                }
                Err(e) => {
                    self.log(format!("Tile {id} failed: {e:#}"));
                    if let Some(r) = self.runtime.as_mut() {
                        r.tile_failed(id);
                    }
                }
            }
        }
        // Point budget: nearest tiles first; meshes are always drawn.
        let eye = self.camera.eye();
        let dist = |id: u32| -> f32 {
            self.runtime.as_ref().and_then(|r| r.bounds(id)).map_or(f32::MAX, |b| {
                let c = Vec3::new(((b.min[0] + b.max[0]) * 0.5) as f32, ((b.min[1] + b.max[1]) * 0.5) as f32, ((b.min[2] + b.max[2]) * 0.5) as f32);
                c.distance(eye)
            })
        };
        let mut order: Vec<(f32, u32)> = update.visible.iter().map(|&id| (dist(id), id)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let budget = (self.ui.point_budget_m * 1e6) as u64;
        let mut total = 0u64;
        let mut drawn = Vec::with_capacity(order.len());
        for (_, id) in order {
            let n = self.tile_points.get(&id).copied().unwrap_or(0);
            if n > 0 && total + n > budget && total > 0 {
                continue;
            }
            total += n;
            drawn.push(id);
        }
        drawn.sort_unstable();
        let drawn_changed = drawn != self.drawn;
        self.drawn = drawn;
        self.drawn_points = total;
        self.visible = update.visible.into_iter().collect();

        if self.recolor_pending {
            self.recolor_pending = false;
            let ids: Vec<u32> = self.tiles.keys().copied().collect();
            for id in ids {
                self.upload_tile(id);
            }
        }

        let moving = self.ui.auto_rotate || self.last_input.elapsed() < Duration::from_millis(300);
        self.busy = loading || moving || self.recolor_pending;
        if let Some(gpu) = &mut self.gpu {
            let r = &mut gpu.renderer;
            if drawn_changed {
                r.set_visible_groups(Some(self.drawn.iter().copied().collect()));
            }
            r.point_stride = if self.ui.adaptive && moving {
                match self.drawn_points {
                    n if n > 3_000_000 => 4,
                    n if n > 1_500_000 => 2,
                    _ => 1,
                }
            } else {
                1
            };
            r.point_size = self.ui.point_size;
            r.show_points = self.ui.show_points;
            r.show_meshes = self.ui.show_meshes;
            let [cr, cg, cb] = self.ui.background;
            r.clear_color = wgpu::Color { r: cr as f64, g: cg as f64, b: cb as f64, a: 1.0 };
        }
        self.update_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    fn render(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        // Frames are drawn on demand, so a long gap is idle time, not a slow frame.
        if dt < 0.25 {
            self.frame_times.push_back(dt);
        }
        while self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        if self.ui.auto_rotate {
            self.camera.yaw += dt * 0.15;
        }

        let Some(window) = self.window.clone() else { return };
        if self.gpu.is_none() {
            return;
        }

        let t_render = Instant::now();
        // Build the UI first (needs &mut self), then draw.
        let raw_input = self.egui_state.as_mut().unwrap().take_egui_input(&window);
        let ctx = self.egui_ctx.clone();
        let full_output = ctx.run(raw_input, |ctx| self.draw_ui(ctx));
        if full_output.viewport_output.values().any(|v| v.repaint_delay.is_zero()) {
            self.busy = true; // egui is animating (hover, spinner, slider drag)
        }
        self.egui_state.as_mut().unwrap().handle_platform_output(&window, full_output.platform_output);
        let paint_jobs = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);

        let view_proj = self.camera.view_proj(self.aspect(), self.scene_radius);
        let eye = self.camera.eye();
        let gpu = self.gpu.as_mut().unwrap();

        let frame = match gpu.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                return;
            }
            Err(e) => {
                eprintln!("surface error: {e:?}");
                return;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        if let Err(e) = gpu.renderer.render_frame(view_proj, eye, &view, Some(&gpu.depth_view), None) {
            eprintln!("render error: {e:?}");
        }

        // egui overlay
        let device = gpu.renderer.device.clone();
        let queue = gpu.renderer.queue.clone();
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.config.width, gpu.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };
        for (id, delta) in &full_output.textures_delta.set {
            gpu.egui_renderer.update_texture(&device, &queue, *id, delta);
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("egui encoder") });
        let extra = gpu.egui_renderer.update_buffers(&device, &queue, &mut encoder, &paint_jobs, &screen);
        {
            // egui-wgpu 0.29 needs RenderPass<'static>; forget_lifetime() detaches the pass from
            // the encoder borrow (wgpu checks the ordering at runtime instead).
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                })
                .forget_lifetime();
            gpu.egui_renderer.render(&mut pass, &paint_jobs, &screen);
        }
        queue.submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        for id in &full_output.textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }
        frame.present();
        self.render_ms = t_render.elapsed().as_secs_f32() * 1000.0;
    }

    // -----------------------------------------------------------------------------------------
    // UI
    // -----------------------------------------------------------------------------------------

    fn draw_ui(&mut self, ctx: &egui::Context) {
        let fps = if self.frame_times.is_empty() {
            0.0
        } else {
            self.frame_times.len() as f32 / self.frame_times.iter().sum::<f32>().max(1e-6)
        };
        let (points, tris, adapter) = self
            .gpu
            .as_ref()
            .map(|g| (g.renderer.point_count(), g.renderer.triangle_count(), g.adapter_name.clone()))
            .unwrap_or_default();
        let rt_stats = self.runtime.as_ref().map(|r| (r.stats(), r.len()));
        let (drawn_pts, stride, draw_calls) = self
            .gpu
            .as_ref()
            .map(|g| (g.renderer.last_points_drawn, g.renderer.point_stride, g.renderer.last_draw_calls))
            .unwrap_or((0, 1, 0));

        // Top bar
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.toggle_value(&mut self.ui.show_panel, "☰ Panel");
                ui.separator();
                let name = self.tileset.as_ref().map(|t| t.name.as_str()).unwrap_or("No tileset");
                ui.strong(name);
                if let Some(ts) = &self.tileset {
                    ui.weak(format!("· {}", ts.kind));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("❓ Help").clicked() {
                        self.ui.show_help = !self.ui.show_help;
                    }
                    if ui.button("⟲ Home").on_hover_text("Frame the whole scene (F)").clicked() {
                        self.camera = self.home_camera;
                    }
                    if self.busy {
                        ui.label(egui::RichText::new(format!("{fps:.0} FPS")).monospace().color(egui::Color32::LIGHT_GREEN));
                    } else {
                        ui.label(egui::RichText::new("idle").monospace().weak())
                            .on_hover_text(format!("Nothing is changing, so nothing is redrawn. Last active rate: {fps:.0} FPS"));
                    }
                });
            });
        });

        // Status bar
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some((s, total)) = rt_stats {
                    let loading = s.in_flight > 0;
                    ui.label(format!("Tiles {}/{} loaded · {} visible", s.loaded, total, self.visible.len()));
                    if loading {
                        ui.spinner();
                    }
                    ui.separator();
                }
                ui.label(format!("{} points drawn of {} · {} triangles", fmt_count(drawn_pts), fmt_count(points), fmt_count(tris)));
                ui.separator();
                ui.weak("Left-drag orbit · Right-drag pan · Wheel zoom · F frame · H help");
            });
        });

        if self.ui.show_panel {
            egui::SidePanel::left("side_panel").resizable(true).default_width(270.0).show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(err) = &self.load_error {
                        ui.colored_label(egui::Color32::from_rgb(255, 110, 110), err);
                        ui.separator();
                    }

                    egui::CollapsingHeader::new("Scene").default_open(true).show(ui, |ui| {
                        if let Some(ts) = &self.tileset {
                            egui::Grid::new("scene_grid").num_columns(2).striped(true).show(ui, |ui| {
                                ui.label("Name");
                                ui.label(&ts.name);
                                ui.end_row();
                                ui.label("Kind");
                                ui.label(&ts.kind);
                                ui.end_row();
                                if let Some(p) = &ts.crs.projected {
                                    ui.label("CRS");
                                    ui.label(format!("EPSG:{}", p.epsg));
                                    ui.end_row();
                                }
                                if let Some(o) = &ts.crs.origin {
                                    ui.label("Origin");
                                    ui.label(format!("{:.5}°, {:.5}°", o.lat, o.lon));
                                    ui.end_row();
                                }
                                let b = ts.root.bounds;
                                ui.label("Extent");
                                ui.label(format!(
                                    "{:.0} × {:.0} × {:.0} m",
                                    b.max[0] - b.min[0],
                                    b.max[2] - b.min[2],
                                    b.max[1] - b.min[1]
                                ));
                                ui.end_row();
                            });
                        }
                        ui.small(self.tileset_path.display().to_string());
                    });

                    egui::CollapsingHeader::new("Display").default_open(true).show(ui, |ui| {
                        ui.checkbox(&mut self.ui.show_points, "Point cloud");
                        ui.checkbox(&mut self.ui.show_meshes, "Meshes");
                        ui.add_space(4.0);
                        ui.label("Colour points by");
                        let before = self.ui.color_mode;
                        ui.horizontal_wrapped(|ui| {
                            for m in ColorMode::ALL {
                                ui.selectable_value(&mut self.ui.color_mode, m, m.label());
                            }
                        });
                        if self.ui.color_mode != before {
                            self.recolor_pending = true;
                        }
                        ui.add(egui::Slider::new(&mut self.ui.point_size, 1.0..=8.0).text("Point size (px)"));
                        ui.horizontal(|ui| {
                            ui.label("Background");
                            ui.color_edit_button_rgb(&mut self.ui.background);
                        });
                        if matches!(self.ui.color_mode, ColorMode::Classification | ColorMode::Rgb) {
                            ui.add_space(4.0);
                            egui::CollapsingHeader::new("Legend (ASPRS)").default_open(self.ui.color_mode == ColorMode::Classification).show(ui, |ui| {
                                for (code, name, rgb) in CLASSES {
                                    ui.horizontal(|ui| {
                                        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                        ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                                        ui.label(format!("{code:>2}  {name}"));
                                    });
                                }
                            });
                        }
                        if self.ui.color_mode == ColorMode::Elevation {
                            ui.horizontal(|ui| {
                                ui.label(format!("{:.1} m", self.height_range.0));
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 12.0), egui::Sense::hover());
                                for i in 0..24 {
                                    let t = i as f32 / 23.0;
                                    let c = ramp(t);
                                    let x0 = rect.left() + rect.width() * i as f32 / 24.0;
                                    let r = egui::Rect::from_min_size(egui::pos2(x0, rect.top()), egui::vec2(rect.width() / 24.0 + 0.5, rect.height()));
                                    ui.painter().rect_filled(r, 0.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                                }
                                ui.label(format!("{:.1} m", self.height_range.1));
                            });
                        }
                    });

                    egui::CollapsingHeader::new("Performance").default_open(true).show(ui, |ui| {
                        ui.add(egui::Slider::new(&mut self.ui.detail_sse, 1.0..=24.0).text("Detail (px error)"))
                            .on_hover_text("Lower = sharper but heavier. Tiles refine until their error on screen is below this.");
                        ui.add(egui::Slider::new(&mut self.ui.point_budget_m, 0.5..=40.0).logarithmic(true).text("Point budget (M)"));
                        if ui.checkbox(&mut self.ui.hide_ground_points, "Hide ground points under terrain").changed() {
                            self.recolor_pending = true;
                        }
                        ui.checkbox(&mut self.ui.adaptive, "Thin points while moving");
                    });

                    egui::CollapsingHeader::new("Camera").default_open(true).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("Frame scene").clicked() {
                                self.camera = self.home_camera;
                            }
                            if ui.button("Top view").clicked() {
                                self.camera.pitch = 1.5;
                                self.camera.yaw = 0.0;
                            }
                        });
                        ui.checkbox(&mut self.ui.auto_rotate, "Auto-rotate");
                        let mut pitch_deg = self.camera.pitch.to_degrees();
                        if ui.add(egui::Slider::new(&mut pitch_deg, 2.0..=89.0).text("Tilt °")).changed() {
                            self.camera.pitch = pitch_deg.to_radians();
                        }
                        let max_d = (self.scene_radius * 8.0).max(100.0);
                        ui.add(egui::Slider::new(&mut self.camera.distance, 1.0..=max_d).logarithmic(true).text("Distance m"));
                        let t = self.camera.target;
                        ui.small(format!("Target ({:.1}, {:.1}, {:.1})", t.x, t.y, t.z));
                    });

                    egui::CollapsingHeader::new("Statistics").default_open(false).show(ui, |ui| {
                        egui::Grid::new("stats_grid").num_columns(2).striped(true).show(ui, |ui| {
                            ui.label("FPS");
                            ui.label(format!("{fps:.1}"));
                            ui.end_row();
                            if let Some((s, total)) = rt_stats {
                                ui.label("Tiles loaded");
                                ui.label(format!("{} / {}", s.loaded, total));
                                ui.end_row();
                                ui.label("Visible tiles");
                                ui.label(format!("{}", self.visible.len()));
                                ui.end_row();
                                ui.label("Tile data");
                                ui.label(format!("{:.1} MB", s.bytes as f64 / 1e6));
                                ui.end_row();
                            }
                            ui.label("Points uploaded");
                            ui.label(fmt_count(points));
                            ui.end_row();
                            ui.label("Points drawn");
                            ui.label(format!("{} (stride {})", fmt_count(drawn_pts), stride));
                            ui.end_row();
                            ui.label("Draw calls (points)");
                            ui.label(draw_calls.to_string());
                            ui.end_row();
                            ui.label("CPU update / render");
                            ui.label(format!("{:.1} / {:.1} ms", self.update_ms, self.render_ms));
                            ui.end_row();
                            ui.label("Triangles");
                            ui.label(fmt_count(tris));
                            ui.end_row();
                            ui.label("GPU");
                            ui.label(&adapter);
                            ui.end_row();
                        });
                    });

                    egui::CollapsingHeader::new("Log").default_open(false).show(ui, |ui| {
                        for line in &self.log {
                            ui.small(line);
                        }
                    });
                });
            });
        }

        if self.ui.show_help {
            egui::Window::new("Controls")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 40.0))
                .open(&mut self.ui.show_help)
                .show(ctx, |ui| {
                    egui::Grid::new("help_grid").num_columns(2).show(ui, |ui| {
                        for (k, v) in [
                            ("Left-drag", "Orbit"),
                            ("Right-drag / Shift+drag", "Pan"),
                            ("Wheel", "Zoom"),
                            ("F", "Frame whole scene"),
                            ("T", "Top view"),
                            ("1-4", "Colour: RGB / Class / Elevation / Intensity"),
                            ("+ / -", "Point size"),
                            ("Tab", "Show/hide panel"),
                            ("H / F1", "This help"),
                            ("Esc", "Quit"),
                        ] {
                            ui.strong(k);
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                });
        }
    }

    fn set_color_mode(&mut self, m: ColorMode) {
        if self.ui.color_mode != m {
            self.ui.color_mode = m;
            self.recolor_pending = true;
        }
    }
}

fn fmt_count(n: u64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.2} M", n as f64 / 1e6),
        n if n >= 10_000 => format!("{:.1} k", n as f64 / 1e3),
        n => n.to_string(),
    }
}

impl ApplicationHandler for ViewerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let title = match &self.tileset {
            Some(ts) => format!("MPT3D Viewer · {}", ts.name),
            None => "MPT3D Viewer".to_string(),
        };
        let window = Arc::new(
            event_loop
                .create_window(WindowAttributes::default().with_title(title).with_inner_size(winit::dpi::LogicalSize::new(1440, 900)))
                .expect("create window"),
        );
        self.egui_state = Some(egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        ));
        self.window = Some(window.clone());
        if let Err(e) = self.init_gpu(window.clone()) {
            self.load_error = Some(format!("GPU init failed: {e:#}"));
            eprintln!("GPU init failed: {e:#}");
        }
        window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: winit::window::WindowId, event: WindowEvent) {
        let consumed = match (&mut self.egui_state, &self.window) {
            (Some(state), Some(window)) => state.on_window_event(window, &event).consumed,
            _ => false,
        };
        let egui_pointer = self.egui_ctx.is_pointer_over_area() || self.egui_ctx.is_using_pointer();
        if !matches!(event, WindowEvent::RedrawRequested) {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        let camera_input = match &event {
            WindowEvent::MouseWheel { .. } => true,
            WindowEvent::CursorMoved { .. } => self.left_down || self.right_down,
            WindowEvent::KeyboardInput { .. } => true,
            _ => false,
        };
        if camera_input {
            self.last_input = Instant::now();
        }
        let egui_keys = self.egui_ctx.wants_keyboard_input();

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => self.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                self.update();
                self.render();
                // Keep drawing only while something changes; otherwise sleep until input.
                if self.busy {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                return;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                if pressed && egui_pointer {
                    return;
                }
                match button {
                    MouseButton::Left => self.left_down = pressed,
                    MouseButton::Right | MouseButton::Middle => self.right_down = pressed,
                    _ => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x, position.y);
                if let Some((lx, ly)) = self.last_cursor {
                    let (dx, dy) = ((x - lx) as f32, (y - ly) as f32);
                    let shift = self.egui_ctx.input(|i| i.modifiers.shift);
                    if self.right_down || (self.left_down && shift) {
                        let h = self.gpu.as_ref().map(|g| g.config.height as f32).unwrap_or(1080.0);
                        self.camera.pan(dx, dy, h);
                    } else if self.left_down {
                        self.camera.yaw -= dx * 0.005;
                        self.camera.pitch = (self.camera.pitch + dy * 0.005).clamp(0.03, 1.55);
                    }
                }
                self.last_cursor = Some((x, y));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if consumed || egui_pointer {
                    return;
                }
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                let max_d = (self.scene_radius * 8.0).max(100.0);
                self.camera.distance = (self.camera.distance * 0.88f32.powf(steps)).clamp(1.0, max_d);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || egui_keys {
                    return;
                }
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => event_loop.exit(),
                    PhysicalKey::Code(KeyCode::KeyF | KeyCode::KeyR) => self.camera = self.home_camera,
                    PhysicalKey::Code(KeyCode::KeyT) => {
                        self.camera.pitch = 1.5;
                        self.camera.yaw = 0.0;
                    }
                    PhysicalKey::Code(KeyCode::KeyH | KeyCode::F1) => self.ui.show_help = !self.ui.show_help,
                    PhysicalKey::Code(KeyCode::Tab) => self.ui.show_panel = !self.ui.show_panel,
                    PhysicalKey::Code(KeyCode::Digit1) => self.set_color_mode(ColorMode::Rgb),
                    PhysicalKey::Code(KeyCode::Digit2) => self.set_color_mode(ColorMode::Classification),
                    PhysicalKey::Code(KeyCode::Digit3) => self.set_color_mode(ColorMode::Elevation),
                    PhysicalKey::Code(KeyCode::Digit4) => self.set_color_mode(ColorMode::Intensity),
                    PhysicalKey::Code(KeyCode::Equal | KeyCode::NumpadAdd) => self.ui.point_size = (self.ui.point_size + 0.5).min(8.0),
                    PhysicalKey::Code(KeyCode::Minus | KeyCode::NumpadSubtract) => self.ui.point_size = (self.ui.point_size - 0.5).max(1.0),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn default_tileset_path() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join("Downloads").join("waikato-scene").join("tileset.json")
}

fn main() -> Result<()> {
    let path = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(default_tileset_path);
    let mut app = ViewerApp::new(path);
    app.load_tileset();

    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop.run_app(&mut app)?;
    Ok(())
}
