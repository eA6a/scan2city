//! Tile selection for a streamed MPT3D tileset, the same on every platform.
//!
//! Each frame the host passes a [`Camera`] in the tileset's local frame and gets an [`Update`]:
//! the tiles to draw, the tiles to start loading (most visible first, bounded concurrency) and
//! the tiles to free (least recently used, only when over the memory budget, never on screen).
//! The host reports finished loads with [`Runtime::tile_loaded`] / [`Runtime::tile_failed`].

use crate::math::{distance_to_box, Frustum, Mat4};
use mpt_format::tileset::{Refine, TileNode, Tileset};
use mpt_format::Bounds;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Pixels of geometric error allowed on screen before refining (lower = sharper, heavier).
    pub max_screen_error: f64,
    /// Decoded tile memory budget in bytes. Above it, tiles off screen are freed down to 80%.
    pub budget_bytes: u64,
    /// Tile loads in flight at once.
    pub max_concurrent: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { max_screen_error: 16.0, budget_bytes: 384_000_000, max_concurrent: 4 }
    }
}

/// The view, expressed in the tileset's local frame (metres, x east, y up, z south).
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// Tileset-local -> clip space (projection * view * model), column-major.
    pub view_proj: Mat4,
    /// Camera position in tileset-local metres.
    pub position: [f64; 3],
    /// Pixels per (metre / metre of distance): `viewport_height / (2 tan(fov_y / 2))` for a
    /// perspective camera, pixels per local metre for an orthographic one.
    pub sse_factor: f64,
    pub perspective: bool,
}

impl Camera {
    pub fn perspective(view_proj: Mat4, position: [f64; 3], viewport_height: f64, fov_y_radians: f64) -> Camera {
        Camera { view_proj, position, sse_factor: viewport_height / (2.0 * (fov_y_radians / 2.0).tan()), perspective: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileState {
    /// Not loaded (or no content).
    Idle = 0,
    Loading = 1,
    Loaded = 2,
    Failed = 3,
}

#[derive(Debug, Clone)]
struct Node {
    bounds: Bounds,
    error: f64,
    refine: Refine,
    content: Option<String>,
    children: Vec<u32>,
    state: TileState,
    bytes: u64,
    last_used: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// Tiles to draw this frame (loaded, selected). Everything else loaded stays hidden.
    pub visible: Vec<u32>,
    /// Tiles to fetch and decode now; they are `Loading` until reported back.
    pub load: Vec<u32>,
    /// Tiles whose GPU resources the host must free now; they are `Idle` again.
    pub evict: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub nodes: usize,
    pub loaded: usize,
    pub in_flight: usize,
    pub bytes: u64,
    pub frame: u64,
}

#[derive(Debug, Clone)]
pub struct Runtime {
    nodes: Vec<Node>,
    pub options: Options,
    frame: u64,
    in_flight: usize,
    bytes: u64,
}

impl Runtime {
    pub fn new(tileset: &Tileset, options: Options) -> Runtime {
        let mut nodes = Vec::new();
        fn add(n: &TileNode, nodes: &mut Vec<Node>) -> u32 {
            let id = nodes.len() as u32;
            nodes.push(Node { bounds: n.bounds, error: n.error, refine: n.refine, content: n.content.clone(), children: vec![], state: TileState::Idle, bytes: 0, last_used: 0 });
            let children: Vec<u32> = n.children.iter().map(|c| add(c, nodes)).collect();
            nodes[id as usize].children = children;
            id
        }
        add(&tileset.root, &mut nodes);
        Runtime { nodes, options, frame: 0, in_flight: 0, bytes: 0 }
    }

    pub fn from_json(json: &[u8], options: Options) -> Result<Runtime, String> {
        let ts: Tileset = serde_json::from_slice(json).map_err(|e| format!("invalid tileset.json: {e}"))?;
        if ts.format != mpt_format::tileset::TILESET_FORMAT {
            return Err(format!("not an MPT3D tileset (format {:?})", ts.format));
        }
        Ok(Runtime::new(&ts, options))
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    /// `.mpt` path of a tile, relative to tileset.json.
    pub fn content(&self, id: u32) -> Option<&str> {
        self.nodes.get(id as usize)?.content.as_deref()
    }
    pub fn bounds(&self, id: u32) -> Option<Bounds> {
        self.nodes.get(id as usize).map(|n| n.bounds)
    }
    pub fn state(&self, id: u32) -> Option<TileState> {
        self.nodes.get(id as usize).map(|n| n.state)
    }
    pub fn stats(&self) -> Stats {
        Stats { nodes: self.nodes.len(), loaded: self.nodes.iter().filter(|n| n.state == TileState::Loaded).count(), in_flight: self.in_flight, bytes: self.bytes, frame: self.frame }
    }

    /// A tile finished loading. Returns false when the runtime no longer wants it (it was reset
    /// or the id is unknown): the host must then free what it decoded.
    pub fn tile_loaded(&mut self, id: u32, bytes: u64) -> bool {
        let Some(n) = self.nodes.get_mut(id as usize) else { return false };
        if n.state != TileState::Loading {
            return false;
        }
        n.state = TileState::Loaded;
        n.bytes = bytes;
        self.bytes += bytes;
        self.in_flight = self.in_flight.saturating_sub(1);
        true
    }

    pub fn tile_failed(&mut self, id: u32) {
        if let Some(n) = self.nodes.get_mut(id as usize) {
            if n.state == TileState::Loading {
                n.state = TileState::Failed;
                self.in_flight = self.in_flight.saturating_sub(1);
            }
        }
    }

    /// Forget every loaded tile (the host freed its GPU resources, e.g. the GL context was lost).
    pub fn reset(&mut self) {
        for n in &mut self.nodes {
            n.state = TileState::Idle;
            n.bytes = 0;
        }
        self.in_flight = 0;
        self.bytes = 0;
    }

    fn sse(&self, id: u32, cam: &Camera) -> f64 {
        self.error_at(self.nodes[id as usize].error, id, cam)
    }

    /// Pixels that `error` metres are at the place of tile `id`.
    fn error_at(&self, error: f64, id: u32, cam: &Camera) -> f64 {
        let d = if cam.perspective { distance_to_box(&self.nodes[id as usize].bounds, cam.position).max(1e-3) } else { 1.0 };
        error * cam.sse_factor / d
    }

    fn ready(&self, id: u32) -> bool {
        let n = &self.nodes[id as usize];
        if n.content.is_some() {
            matches!(n.state, TileState::Loaded | TileState::Failed)
        } else {
            n.children.iter().all(|&c| self.ready(c))
        }
    }

    pub fn update(&mut self, cam: &Camera) -> Update {
        self.frame += 1;
        let frustum = Frustum::from_matrix(&cam.view_proj);
        let mut sel = Selection { visible: Vec::new(), wanted: Vec::new() };
        if !self.nodes.is_empty() {
            self.visit(0, cam, &frustum, &mut sel);
        }
        let mut out = Update { visible: sel.visible, ..Default::default() };

        // load the most visible missing tiles first (stable: ties keep traversal order)
        sel.wanted.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (id, _) in sel.wanted {
            if self.in_flight >= self.options.max_concurrent {
                break;
            }
            let n = &mut self.nodes[id as usize];
            if n.state != TileState::Idle {
                continue; // requested twice this frame
            }
            n.state = TileState::Loading;
            self.in_flight += 1;
            out.load.push(id);
        }

        // over budget: free the least recently used tiles that are not on screen
        if self.bytes > self.options.budget_bytes {
            let target = (self.options.budget_bytes as f64 * 0.8) as u64;
            let mut loaded: Vec<u32> = (0..self.nodes.len() as u32).filter(|&i| self.nodes[i as usize].state == TileState::Loaded && !out.visible.contains(&i)).collect();
            loaded.sort_by_key(|&i| self.nodes[i as usize].last_used);
            for id in loaded {
                if self.bytes <= target {
                    break;
                }
                let n = &mut self.nodes[id as usize];
                self.bytes -= n.bytes;
                n.bytes = 0;
                n.state = TileState::Idle;
                out.evict.push(id);
            }
        }
        out
    }

    fn request(&self, id: u32, priority: f64, sel: &mut Selection) {
        let n = &self.nodes[id as usize];
        if n.content.is_some() && n.state == TileState::Idle {
            sel.wanted.push((id, priority));
        }
    }

    fn show_or_request(&self, id: u32, priority: f64, sel: &mut Selection) {
        if self.nodes[id as usize].state == TileState::Loaded {
            sel.visible.push(id);
        } else {
            self.request(id, priority, sel);
        }
    }

    fn visit(&mut self, id: u32, cam: &Camera, frustum: &Frustum, sel: &mut Selection) {
        if !frustum.intersects(&self.nodes[id as usize].bounds) {
            return;
        }
        self.nodes[id as usize].last_used = self.frame;
        let err = self.sse(id, cam);
        let children = self.nodes[id as usize].children.clone();
        if err <= self.options.max_screen_error || children.is_empty() {
            self.show_or_request(id, err, sel);
            return;
        }
        if self.nodes[id as usize].refine == Refine::Replace {
            let in_view: Vec<u32> = children.into_iter().filter(|&c| frustum.intersects(&self.nodes[c as usize].bounds)).collect();
            if in_view.iter().all(|&c| self.ready(c)) {
                for c in in_view {
                    self.visit(c, cam, frustum, sel);
                }
            } else {
                // keep the coarse tile up until its children can replace it (no holes while streaming)
                self.show_or_request(id, err * 2.0, sel);
                for c in in_view {
                    self.nodes[c as usize].last_used = self.frame;
                    // what it takes off the screen is its parent's error; its own may be 0
                    let p = self.error_at(self.nodes[id as usize].error, c, cam);
                    self.request(c, p, sel);
                }
            }
        } else {
            self.show_or_request(id, err * 2.0, sel);
            for c in children {
                self.visit(c, cam, frustum, sel);
            }
        }
    }

    /// Get visible tiles for the current camera (includes loaded tiles ready to render).
    pub fn visible_tiles(&self, cam: &Camera) -> Vec<u32> {
        let frustum = Frustum::from_matrix(&cam.view_proj);
        let mut visible = Vec::new();
        if !self.nodes.is_empty() {
            self.collect_visible_tiles(0, &frustum, &mut visible);
        }
        visible
    }

    fn collect_visible_tiles(&self, id: u32, frustum: &Frustum, visible: &mut Vec<u32>) {
        if !frustum.intersects(&self.nodes[id as usize].bounds) {
            return;
        }
        let n = &self.nodes[id as usize];
        if n.state == TileState::Loaded && n.content.is_some() {
            visible.push(id);
        }
        for &child in &n.children {
            self.collect_visible_tiles(child, frustum, visible);
        }
    }

}





struct Selection {
    visible: Vec<u32>,
    wanted: Vec<(u32, f64)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{mul, IDENTITY};
    use mpt_format::tileset::{Crs, Stats as TsStats};

    fn node(min: [f64; 3], max: [f64; 3], error: f64, refine: Refine, content: &str, children: Vec<TileNode>) -> TileNode {
        TileNode { bounds: Bounds { min, max }, error, refine, content: Some(content.into()), children }
    }

    /// A model LOD chain lod2 -> lod1 -> full (refine replace), as `mpt model` writes it.
    fn lod_chain() -> Tileset {
        let b = ([-10.0, 0.0, -10.0], [10.0, 20.0, 10.0]);
        let full = node(b.0, b.1, 0.0, Refine::Replace, "full.mpt", vec![]);
        let lod1 = node(b.0, b.1, 0.2, Refine::Replace, "lod1.mpt", vec![full]);
        let lod2 = node(b.0, b.1, 0.8, Refine::Replace, "lod2.mpt", vec![lod1]);
        Tileset { format: "mpt-tileset".into(), version: 1, name: "m".into(), kind: "model".into(), crs: Crs::default(), root: lod2, stats: TsStats::default() }
    }

    /// Simple perspective camera on the +z axis looking at the origin.
    fn camera_at(z: f64) -> Camera {
        let fov = 60f64.to_radians();
        let f = 1.0 / (fov / 2.0).tan();
        let (near, far) = (0.1, 10_000.0);
        let proj = [f, 0.0, 0.0, 0.0, 0.0, f, 0.0, 0.0, 0.0, 0.0, (far + near) / (near - far), -1.0, 0.0, 0.0, 2.0 * far * near / (near - far), 0.0];
        let mut view = IDENTITY;
        view[13] = -10.0;
        view[14] = -z;
        Camera::perspective(mul(&proj, &view), [0.0, 10.0, z], 1000.0, fov)
    }

    fn run_until_settled(rt: &mut Runtime, cam: &Camera) -> Update {
        for _ in 0..10 {
            let u = rt.update(cam);
            if u.load.is_empty() {
                return u;
            }
            for id in u.load {
                rt.tile_loaded(id, 1000);
            }
        }
        rt.update(cam)
    }

    #[test]
    fn far_away_draws_the_coarsest_lod() {
        let mut rt = Runtime::new(&lod_chain(), Options::default());
        let u = run_until_settled(&mut rt, &camera_at(5000.0));
        assert_eq!(u.visible, vec![0]);
        assert_eq!(rt.content(0), Some("lod2.mpt"));
    }

    #[test]
    fn the_finest_tile_does_not_wait_for_coarser_ones() {
        let b = ([-10.0, 0.0, -10.0], [10.0, 20.0, 10.0]);
        // walls whose pictures are 0.8 m too coarse, beside points that miss 0.3 m
        let walls = node(b.0, b.1, 0.8, Refine::Replace, "far.mpt", vec![node(b.0, b.1, 0.0, Refine::Replace, "near.mpt", vec![])]);
        let points = node(b.0, b.1, 0.3, Refine::Add, "points.mpt", vec![]);
        let root = TileNode { content: None, ..node(b.0, b.1, 5.0, Refine::Add, "", vec![points, walls]) };
        let t = Tileset { root, ..lod_chain() };
        let mut rt = Runtime::new(&t, Options { max_concurrent: 1, ..Default::default() });
        let mut order = vec![];
        for _ in 0..3 {
            let u = rt.update(&camera_at(14.0));
            for id in u.load {
                order.push(rt.content(id).unwrap().to_string());
                rt.tile_loaded(id, 1000);
            }
        }
        assert_eq!(order, ["far.mpt", "near.mpt", "points.mpt"]);
    }

    #[test]
    fn close_up_refines_to_full_detail_without_holes() {
        let mut rt = Runtime::new(&lod_chain(), Options::default());
        let cam = camera_at(12.0);
        // first frame: only the root is wanted (nothing ready to replace it)
        let u = rt.update(&cam);
        assert!(u.visible.is_empty());
        assert_eq!(u.load, vec![0, 1]); // coarse tile first by priority 2x, then its child
        for id in u.load {
            rt.tile_loaded(id, 1000);
        }
        // the parent stays up until the full-detail grandchild is in
        let u = rt.update(&cam);
        assert_eq!(u.visible, vec![1]);
        assert_eq!(u.load, vec![2]);
        rt.tile_loaded(2, 1000);
        let u = rt.update(&cam);
        assert_eq!(u.visible, vec![2]);
        assert!(u.load.is_empty());
    }

    #[test]
    fn off_screen_tiles_are_culled() {
        let mut rt = Runtime::new(&lod_chain(), Options::default());
        let mut cam = camera_at(30.0);
        cam.view_proj[12] += 1000.0; // shove the view far sideways
        let u = rt.update(&cam);
        assert!(u.visible.is_empty() && u.load.is_empty());
    }

    #[test]
    fn concurrency_and_budget_are_respected() {
        // a flat add-refined quadtree of 8 children, each 50 MB
        let children = (0..8).map(|i| node([i as f64 * 10.0 - 40.0, 0.0, -5.0], [i as f64 * 10.0 - 30.0, 5.0, 5.0], 0.0, Refine::Add, &format!("c{i}.mpt"), vec![])).collect();
        let mut ts = lod_chain();
        ts.root = node([-40.0, 0.0, -5.0], [40.0, 5.0, 5.0], 50.0, Refine::Add, "root.mpt", children);
        let mut rt = Runtime::new(&ts, Options { max_concurrent: 3, budget_bytes: 200_000_000, ..Default::default() });
        let cam = camera_at(60.0);
        let u = rt.update(&cam);
        assert_eq!(u.load.len(), 3);
        for id in u.load {
            rt.tile_loaded(id, 50_000_000);
        }
        let u = rt.update(&cam);
        assert_eq!(u.load.len(), 3);
        for id in u.load {
            rt.tile_loaded(id, 50_000_000);
        }
        // now 300 MB loaded, everything visible: nothing on screen may be evicted
        let u = rt.update(&cam);
        assert!(u.evict.is_empty());
        // look away: off-screen tiles go, down to 80% of the budget
        let mut away = cam;
        away.view_proj[12] += 1000.0;
        let u = rt.update(&away);
        assert!(!u.evict.is_empty());
        assert!(rt.stats().bytes <= 160_000_000);
        for id in u.evict {
            assert_eq!(rt.state(id), Some(TileState::Idle));
        }
    }

    #[test]
    fn late_results_after_reset_are_refused() {
        let mut rt = Runtime::new(&lod_chain(), Options::default());
        let u = rt.update(&camera_at(5000.0));
        rt.reset();
        assert!(!rt.tile_loaded(u.load[0], 10));
        assert_eq!(rt.stats().bytes, 0);
    }
}
