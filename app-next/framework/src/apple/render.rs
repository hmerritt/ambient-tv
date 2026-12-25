use super::{
    bitmap::Bitmap,
    video::{Player, TextureCache, VideoFrame},
};
use crate::{
    backend::{Canvas, Release, Source, Status},
    crop, Draw, Rect,
};
use core_graphics::geometry::CGSize;
use core_text::font::CTFont;
use metal::*;
use std::{collections::HashMap, path::PathBuf, rc::Rc, sync::Arc};

const FORMAT: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;
const FULL: Rect = Rect(0., 0., 1., 1.);
#[derive(Clone)]
enum Image {
    Still(Texture),
    Video(Rc<VideoFrame>),
}
impl Image {
    fn texture(&self) -> &TextureRef {
        match self {
            Self::Still(t) => t,
            Self::Video(v) => v.texture(),
        }
    }
}
fn upload(device: &Device, bitmap: Bitmap) -> Image {
    let desc = TextureDescriptor::new();
    desc.set_pixel_format(FORMAT);
    desc.set_width(bitmap.w as _);
    desc.set_height(bitmap.h as _);
    desc.set_usage(MTLTextureUsage::ShaderRead);
    let t = device.new_texture(&desc);
    t.replace_region(
        MTLRegion::new_2d(0, 0, bitmap.w as _, bitmap.h as _),
        0,
        bitmap.pixels.as_ptr().cast(),
        (bitmap.w * 4) as _,
    );
    Image::Still(t)
}
fn color(rgb: u32) -> [f32; 4] {
    [
        ((rgb >> 16) & 255) as f32 / 255.,
        ((rgb >> 8) & 255) as f32 / 255.,
        (rgb & 255) as f32 / 255.,
        1.,
    ]
}

struct Batch {
    command: CommandBuffer,
    // CVMetalTexture owns the pixel buffer lease, not the MTLTexture.
    _images: Vec<(Image, [[f32; 4]; 4])>,
}
impl Drop for Batch {
    fn drop(&mut self) {
        self.command.wait_until_completed();
    }
}

pub struct Renderer {
    pub(super) layer: MetalLayer,
    device: Device,
    queue: CommandQueue,
    pipeline: RenderPipelineState,
    cache: TextureCache,
    images: HashMap<u64, Image>,
    players: HashMap<u64, Player>,
    font: CTFont,
    labels: HashMap<(String, u32, u32), Image>,
    assets: PathBuf,
    white: Image,
    commands: Vec<(Image, [[f32; 4]; 4])>,
    submitted: Option<Batch>,
    size: Rect,
    safe: Rect,
    scale: f32,
    background: MTLClearColor,
}
impl Renderer {
    pub(super) fn new(assets: PathBuf) -> Result<Self, String> {
        let device = Device::system_default().ok_or("No Metal device")?;
        let layer = MetalLayer::new();
        layer.set_device(&device);
        layer.set_pixel_format(FORMAT);
        layer.set_opaque(true);
        let queue = device.new_command_queue();
        let library =
            device.new_library_with_source(include_str!("quad.metal"), &CompileOptions::new())?;
        let desc = RenderPipelineDescriptor::new();
        desc.set_vertex_function(Some(&*library.get_function("scene_vertex", None)?));
        desc.set_fragment_function(Some(&*library.get_function("scene_fragment", None)?));
        let target = desc.color_attachments().object_at(0).unwrap();
        target.set_pixel_format(FORMAT);
        target.set_blending_enabled(true);
        target.set_source_rgb_blend_factor(MTLBlendFactor::One);
        target.set_source_alpha_blend_factor(MTLBlendFactor::One);
        target.set_destination_rgb_blend_factor(MTLBlendFactor::OneMinusSourceAlpha);
        target.set_destination_alpha_blend_factor(MTLBlendFactor::OneMinusSourceAlpha);
        let pipeline = device.new_render_pipeline_state(&desc)?;
        let white = upload(
            &device,
            Bitmap {
                w: 1,
                h: 1,
                pixels: vec![255; 4],
            },
        );
        let cache = TextureCache::new(&device).ok_or("Cannot create Core Video texture cache")?;
        let font = std::fs::read(assets.join("Roboto-Medium.ttf"))
            .ok()
            .and_then(|bytes| core_text::font::new_from_buffer(&bytes).ok())
            .or_else(|| core_text::font::new_from_name("Helvetica", 16.).ok())
            .ok_or("No font available")?;
        Ok(Self {
            layer,
            device,
            queue,
            pipeline,
            cache,
            font,
            assets,
            white,
            images: HashMap::new(),
            players: HashMap::new(),
            labels: HashMap::new(),
            commands: Vec::new(),
            submitted: None,
            size: FULL,
            safe: FULL,
            scale: 1.,
            background: MTLClearColor::new(1., 1., 1., 1.),
        })
    }
    pub(super) fn resize(&mut self, w: f32, h: f32, scale: f32, safe: Rect) {
        if self.size.2 != w || self.size.3 != h || self.scale != scale {
            self.layer.set_contents_scale(scale as _);
            self.layer.set_drawable_size(CGSize::new(w as _, h as _));
            self.size = Rect(0., 0., w, h);
            self.scale = scale;
        }
        self.safe = safe;
    }
    pub(super) fn suspend(&mut self) {
        self.players.clear();
        self.images.clear();
        self.commands.clear();
        self.labels.clear();
        self.submitted = None;
    }
    pub(super) fn playing(&self) -> bool {
        !self.players.is_empty()
    }
    fn quad(
        &mut self,
        img: Image,
        Rect(x, y, w, h): Rect,
        Rect(u, v, du, dv): Rect,
        rgb: u32,
        top: f32,
        bottom: f32,
    ) {
        let Rect(_, _, sw, sh) = self.size;
        self.commands.push((
            img,
            [
                [x / sw, y / sh, w / sw, h / sh],
                [u, v, du, dv],
                color(rgb),
                [top, bottom, 0., 0.],
            ],
        ));
    }
    pub(super) fn present(&mut self) -> bool {
        let Some(drawable) = self.layer.next_drawable() else {
            return false;
        };
        let pass = RenderPassDescriptor::new();
        let target = pass.color_attachments().object_at(0).unwrap();
        target.set_texture(Some(drawable.texture()));
        target.set_load_action(MTLLoadAction::Clear);
        target.set_clear_color(self.background);
        target.set_store_action(MTLStoreAction::Store);
        let command = self.queue.new_command_buffer();
        let enc = command.new_render_command_encoder(pass);
        enc.set_render_pipeline_state(&self.pipeline);
        for (image, quad) in &self.commands {
            enc.set_vertex_bytes(0, std::mem::size_of_val(quad) as _, quad.as_ptr().cast());
            enc.set_fragment_texture(0, Some(image.texture()));
            enc.draw_primitives(MTLPrimitiveType::TriangleStrip, 0, 4);
        }
        enc.end_encoding();
        command.present_drawable(drawable);
        command.commit();
        self.submitted = Some(Batch {
            command: command.to_owned(),
            _images: std::mem::take(&mut self.commands),
        });
        true
    }
}

impl Draw for Renderer {
    fn fill(&mut self, r: Rect, rgb: u32, top: f32, bottom: f32) {
        self.quad(self.white.clone(), r, FULL, rgb, top, bottom)
    }
    fn image(&mut self, id: u64, dest: Rect, alpha: f32) {
        if let Some(img) = self.images.get(&id).cloned() {
            let texture = img.texture();
            let uv = crop(texture.width() as f32, texture.height() as f32, dest);
            self.quad(img, dest, uv, 0xffffff, alpha, alpha);
        }
    }
    fn text(
        &mut self,
        s: &str,
        size: f32,
        limit: f32,
        pos: (f32, f32),
        anchor: (f32, f32),
        rgb: u32,
        alpha: f32,
    ) -> (f32, f32) {
        if s.is_empty() {
            return (0., 0.);
        }
        let key = (s.to_owned(), size.to_bits(), limit as u32);
        if self.labels.len() > 48 {
            self.labels.clear()
        }
        let img = self
            .labels
            .entry(key)
            .or_insert_with(|| upload(&self.device, Bitmap::label(&self.font, s, size, limit)))
            .clone();
        let (w, h) = (img.texture().width() as f32, img.texture().height() as f32);
        self.quad(
            img,
            Rect(
                (pos.0 - anchor.0 * w).round(),
                (pos.1 - anchor.1 * h).round(),
                w,
                h,
            ),
            FULL,
            rgb,
            alpha,
            alpha,
        );
        (w, h)
    }
}
impl Canvas for Renderer {
    type Photo = Bitmap;
    fn screen(&self) -> Rect {
        self.size
    }
    fn safe_area(&self) -> Rect {
        self.safe
    }
    fn scale(&self) -> (f32, f32) {
        (self.scale, self.scale)
    }
    fn clear(&mut self, rgb: u32) {
        self.commands.clear();
        let [r, g, b, _] = color(rgb);
        self.background = MTLClearColor::new(r as _, g as _, b as _, 1.);
    }
    fn icon(&mut self, id: u64, path: &str) {
        if !self.images.contains_key(&id) {
            if let Some(bitmap) = Bitmap::read(&self.assets.join(path), 256) {
                self.upload(id, bitmap);
            }
        }
    }
    fn upload(&mut self, id: u64, photo: Bitmap) -> bool {
        self.images.insert(id, upload(&self.device, photo));
        true
    }
    fn remove(&mut self, id: u64) {
        self.images.remove(&id);
        self.players.remove(&id);
    }
    fn play(&mut self, id: u64, source: Arc<dyn Source>, _after: Option<Release>) -> bool {
        let Some(player) = Player::new(source) else {
            return false;
        };
        self.players.insert(id, player);
        true
    }
    fn video_status(&mut self, id: u64) -> Status {
        let Some(p) = self.players.get_mut(&id) else {
            return Status::Failed;
        };
        match p.frame(&self.cache) {
            Ok(Some(frame)) => {
                self.images.insert(id, Image::Video(Rc::new(frame)));
                Status::Playing
            }
            Ok(None) if self.images.contains_key(&id) => Status::Playing,
            Ok(None) => Status::Waiting,
            Err(s) => s,
        }
    }
    fn freeze(&mut self, id: u64) -> Option<Release> {
        self.images.get(&id)?;
        drop(self.players.remove(&id)?);
        Some(Arc::new(std::sync::atomic::AtomicBool::new(true)))
    }
}
