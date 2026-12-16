use std::{
    borrow::Cow,
    collections::HashMap,
    num::NonZeroU64,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use wgpu::naga;

const MAX_BATCH_BYTES: usize = 512 * 1024 * 1024;
const MAX_TEXTURE_BYTES: u64 = 1536 * 1024 * 1024;
const MAX_SESSIONS: usize = 16;
const VERTEX: &str = r#"
struct Vertex { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn main(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Vertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
"#;
const SOURCE_PYRAMID: &str = r#"
struct PyramidConfig { output_size: vec2<f32>, source_maximum: f32, is_linear: f32 }
@group(0) @binding(0) var source: texture_2d<SOURCE_TYPE>;
@group(0) @binding(1) var<uniform> config: PyramidConfig;
@fragment fn main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let scale = vec2<f32>(textureDimensions(source)) / config.output_size;
    let start = floor(position.xy) * scale;
    let end = start + scale;
    let low = vec2<i32>(floor(start));
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            let pixel = low + vec2<i32>(x, y);
            let weight = max(vec2<f32>(0.0), min(end, vec2<f32>(pixel + 1)) - max(start, vec2<f32>(pixel)));
            if (weight.x * weight.y > 0.0) {
                var color = vec3<f32>(textureLoad(source, pixel, 0).rgb) / config.source_maximum;
                if (config.is_linear == 0.0) {
                    color = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0));
                    color = select(pow((color + 0.055) / 1.055, vec3<f32>(2.4)), color / 12.92, color <= vec3<f32>(0.04045));
                }
                sum += color * weight.x * weight.y;
            }
        }
    }
    return vec4<f32>(sum / (scale.x * scale.y), 1.0);
}
"#;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NativeGpuInfo {
    pub backend: String,
    pub adapter: String,
    pub device_type: String,
    pub max_texture_dimension: u32,
    pub max_texture_array_layers: u32,
    pub max_color_attachments: u32,
    pub max_color_attachment_bytes_per_sample: u32,
    pub rendered_frames: u64,
    pub rendered_passes: u64,
    pub active_sessions: usize,
    pub texture_bytes: u64,
    pub last_frame_ms: f64,
    pub last_prepare_ms: f64,
    pub last_gpu_wait_ms: f64,
    pub last_pack_ms: f64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub session: String,
    #[serde(default)]
    pub shaders: Vec<ShaderSpec>,
    #[serde(default)]
    pub textures: Vec<TextureSpec>,
    #[serde(default)]
    pub delete_textures: Vec<u32>,
    #[serde(default)]
    pub passes: Vec<Pass>,
    #[serde(default)]
    pub reads: Vec<Read>,
    #[serde(default)]
    pub release: bool,
    #[serde(default)]
    pub info: bool,
    #[serde(default)]
    pub include_timing: bool,
}

#[derive(Deserialize)]
pub struct ShaderSpec {
    pub id: u32,
    pub source: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureSpec {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default = "one")]
    pub layers: u32,
    pub format: String,
    pub source: Option<String>,
    #[serde(default)]
    pub flip_y: bool,
    pub offset: Option<usize>,
    pub length: Option<usize>,
    pub pyramid: Option<SourcePyramid>,
}

#[derive(Deserialize)]
pub struct SourcePyramid {
    pub source: u32,
    pub maximum: f32,
    pub linear: bool,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
pub struct ByteRange {
    pub offset: usize,
    pub length: usize,
}

#[derive(Deserialize)]
pub struct Pass {
    pub shader: u32,
    pub targets: Vec<u32>,
    pub textures: Vec<u32>,
    pub uniforms: ByteRange,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub texture: u32,
    pub format: String,
    #[serde(default)]
    pub flip_y: bool,
}

struct Texture {
    value: wgpu::Texture,
    view: wgpu::TextureView,
    array_view: wgpu::TextureView,
    width: u32,
    height: u32,
    layers: u32,
    format: wgpu::TextureFormat,
    bytes: u64,
}

struct Shader {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    textures: Vec<(u32, wgpu::TextureViewDimension)>,
    sampler_binding: Option<u32>,
    pipelines: HashMap<Vec<Option<wgpu::TextureFormat>>, wgpu::RenderPipeline>,
}

#[derive(Default)]
struct Session {
    shaders: HashMap<u32, Arc<str>>,
    textures: HashMap<u32, Texture>,
    uniform_buffers: [Option<(wgpu::Buffer, u64)>; 2],
    uniform_slot: usize,
    read_buffers: [Option<(wgpu::Buffer, u64)>; 2],
    identity: Arc<()>,
}

pub enum NativeGpuSubmission {
    Complete(Vec<u8>),
    Readback(NativeReadback),
}

struct ReadLayout {
    offset: usize,
    row_bytes: usize,
    padded_row: usize,
    width: usize,
    height: usize,
    format: wgpu::TextureFormat,
    output_bpp: usize,
    flip_y: bool,
    swap_rb: bool,
}

struct ReadbackTiming {
    started: Instant,
    wait_started: Instant,
    include_timing: bool,
    has_passes: bool,
    prepare_ms: f64,
    gpu_wait_ms: f64,
    pack_ms: f64,
}

pub struct NativeReadback {
    session: String,
    identity: Arc<()>,
    device: wgpu::Device,
    buffer: (wgpu::Buffer, u64),
    submission: wgpu::SubmissionIndex,
    receiver: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    layouts: Vec<ReadLayout>,
    read_size: u64,
    output_size: usize,
    timing: ReadbackTiming,
}

impl NativeReadback {
    pub fn read(&mut self) -> Result<Vec<u8>, String> {
        let result = (|| {
            self.device
                .poll(wgpu::PollType::WaitForSubmissionIndex(
                    self.submission.clone(),
                ))
                .map_err(|error| format!("Native GPU wait: {error}"))?;
            self.receiver
                .recv_timeout(Duration::from_secs(2))
                .map_err(|error| format!("Native readback callback: {error}"))?
                .map_err(|error| format!("Native readback: {error}"))?;
            let mapped = self.buffer.0.slice(..self.read_size).get_mapped_range();
            self.timing.gpu_wait_ms = self.timing.wait_started.elapsed().as_secs_f64() * 1000.0;
            let pack_started = Instant::now();
            let mut output =
                Vec::with_capacity(self.output_size + usize::from(self.timing.include_timing) * 8);
            for layout in &self.layouts {
                let output_size = layout.width * layout.height * layout.output_bpp;
                let start = output.len();
                output.resize(start + output_size, 0);
                let convert_row = |(row, destination): (usize, &mut [u8])| {
                    let row = if layout.flip_y {
                        layout.height - 1 - row
                    } else {
                        row
                    };
                    let source = &mapped[layout.offset + row * layout.padded_row
                        ..layout.offset + row * layout.padded_row + layout.row_bytes];
                    convert_pixels(
                        source,
                        destination,
                        layout.format,
                        layout.output_bpp,
                        layout.swap_rb,
                    );
                };
                if output_size >= 256 * 1024
                    && let Some(pool) = crate::compute::pool()
                {
                    pool.install(|| {
                        output[start..]
                            .par_chunks_mut(layout.width * layout.output_bpp)
                            .enumerate()
                            .for_each(convert_row)
                    });
                } else {
                    output[start..]
                        .chunks_mut(layout.width * layout.output_bpp)
                        .enumerate()
                        .for_each(convert_row);
                }
            }
            self.timing.pack_ms = pack_started.elapsed().as_secs_f64() * 1000.0;
            if self.timing.include_timing {
                output.extend_from_slice(
                    &(self.timing.started.elapsed().as_secs_f64() * 1000.0).to_le_bytes(),
                );
            }
            Ok(output)
        })();
        self.buffer.0.unmap();
        result
    }
}

pub struct NativeGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vertex: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    info: NativeGpuInfo,
    sessions: HashMap<String, Session>,
    shader_cache: HashMap<Arc<str>, Shader>,
    pyramid_pipelines: HashMap<bool, wgpu::RenderPipeline>,
    texture_bytes: u64,
    prepared_source: Option<(
        String,
        crate::NativeSourceFormat,
        bool,
        u32,
        u32,
        u64,
        wgpu::Texture,
    )>,
    last_uploaded_source: Option<String>,
}

pub fn expand_source_for_gpu(
    source: &crate::RawSource,
    flip_y: bool,
) -> (wgpu::TextureFormat, u32, Cow<'_, [u8]>) {
    match source.format {
        crate::NativeSourceFormat::Rgb16 => (
            wgpu::TextureFormat::Rgba16Uint,
            8,
            Cow::Owned(expand_rgb16(
                &source.data,
                source.width as usize,
                source.height as usize,
                flip_y,
            )),
        ),
        crate::NativeSourceFormat::Rgb8 => (
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            Cow::Owned(expand_rgb8(
                &source.data,
                source.width as usize,
                source.height as usize,
                flip_y,
            )),
        ),
        crate::NativeSourceFormat::Rgba8 => {
            let pixels = if flip_y {
                Cow::Owned(flip_rows(
                    &source.data,
                    source.width as usize * 4,
                    source.height as usize,
                    1,
                ))
            } else {
                Cow::Borrowed(source.data.as_slice())
            };
            (wgpu::TextureFormat::Rgba8Unorm, 4, pixels)
        }
    }
}

impl NativeGpu {
    pub fn new() -> Result<Self, String> {
        let backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        }))
        .map_err(|error| format!("Native GPU unavailable: {error}"))?;
        let adapter_info = adapter.get_info();
        let supported = adapter.limits();
        let limits = wgpu::Limits {
            max_texture_dimension_2d: supported.max_texture_dimension_2d,
            max_texture_array_layers: supported.max_texture_array_layers,
            max_color_attachment_bytes_per_sample: supported.max_color_attachment_bytes_per_sample,
            max_color_attachments: supported.max_color_attachments,
            max_buffer_size: supported.max_buffer_size.min(MAX_TEXTURE_BYTES),
            ..wgpu::Limits::default()
        };
        let features =
            adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Darkroom native rendering"),
            required_features: features,
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|error| format!("Native GPU device: {error}"))?;
        let vertex = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Darkroom fullscreen triangle"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(VERTEX)),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let info = NativeGpuInfo {
            backend: format!("{:?}", adapter_info.backend),
            adapter: adapter_info.name,
            device_type: format!("{:?}", adapter_info.device_type),
            max_texture_dimension: device.limits().max_texture_dimension_2d,
            max_texture_array_layers: device.limits().max_texture_array_layers,
            max_color_attachments: device.limits().max_color_attachments,
            max_color_attachment_bytes_per_sample: device
                .limits()
                .max_color_attachment_bytes_per_sample,
            rendered_frames: 0,
            rendered_passes: 0,
            active_sessions: 0,
            texture_bytes: 0,
            last_frame_ms: 0.0,
            last_prepare_ms: 0.0,
            last_gpu_wait_ms: 0.0,
            last_pack_ms: 0.0,
        };
        Ok(Self {
            device,
            queue,
            vertex,
            sampler,
            info,
            sessions: HashMap::new(),
            shader_cache: HashMap::new(),
            pyramid_pipelines: HashMap::new(),
            texture_bytes: 0,
            prepared_source: None,
            last_uploaded_source: None,
        })
    }

    pub fn info(&self) -> NativeGpuInfo {
        NativeGpuInfo {
            active_sessions: self.sessions.len(),
            texture_bytes: self.texture_bytes,
            ..self.info.clone()
        }
    }

    pub fn clear_sessions(&mut self) {
        self.sessions.clear();
        self.prepared_source = None;
        self.last_uploaded_source = None;
        self.texture_bytes = 0;
    }

    #[allow(dead_code)]
    pub fn prepare_source(
        &mut self,
        handle: String,
        source: &crate::RawSource,
        flip_y: bool,
    ) -> Result<(), String> {
        let (wgpu_format, bpp, expanded) = expand_source_for_gpu(source, flip_y);
        self.prepare_source_expanded(
            handle,
            source.format,
            source.width,
            source.height,
            flip_y,
            wgpu_format,
            bpp,
            &expanded,
        )
    }

    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn prepare_source_expanded(
        &mut self,
        handle: String,
        format: crate::NativeSourceFormat,
        width: u32,
        height: u32,
        flip_y: bool,
        wgpu_format: wgpu::TextureFormat,
        bpp: u32,
        expanded: &[u8],
    ) -> Result<(), String> {
        if self.last_uploaded_source.as_deref() == Some(handle.as_str()) {
            return Ok(());
        }
        if let Some((_, _, _, _, _, old_bytes, _)) = self.prepared_source.take() {
            self.texture_bytes -= old_bytes;
        }
        let bytes = u64::from(width) * u64::from(height) * u64::from(bpp);
        if width == 0
            || height == 0
            || width > self.info.max_texture_dimension
            || height > self.info.max_texture_dimension
            || self.texture_bytes + bytes > MAX_TEXTURE_BYTES
            || expanded.len() as u64 != bytes
        {
            return Ok(());
        }
        self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Darkroom prepared source"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            expanded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * bpp),
                rows_per_image: Some(height),
            },
            extent,
        );
        self.queue.submit([]);
        let validation = pollster::block_on(self.device.pop_error_scope());
        let memory = pollster::block_on(self.device.pop_error_scope());
        if let Some(error) = validation.or(memory) {
            return Err(format!("Native GPU: {error}"));
        }
        self.prepared_source = Some((handle, format, flip_y, width, height, bytes, texture));
        self.texture_bytes += bytes;
        Ok(())
    }

    // Used by tests and the benchmark binary; production splits submit and
    // complete_readback so the GPU lock is not held while waiting.
    #[allow(dead_code)]
    pub fn execute(
        &mut self,
        bytes: &[u8],
        raw_sources: &std::sync::Mutex<crate::RawSources>,
    ) -> Result<Vec<u8>, String> {
        match self.submit(bytes, raw_sources)? {
            NativeGpuSubmission::Complete(bytes) => Ok(bytes),
            NativeGpuSubmission::Readback(mut readback) => {
                let result = readback.read();
                self.complete_readback(readback, result)
            }
        }
    }

    pub fn submit(
        &mut self,
        bytes: &[u8],
        raw_sources: &std::sync::Mutex<crate::RawSources>,
    ) -> Result<NativeGpuSubmission, String> {
        if bytes.len() < 4 || bytes.len() > MAX_BATCH_BYTES {
            return Err("Invalid native GPU batch length".into());
        }
        let json_len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        if json_len > 8 * 1024 * 1024 || json_len > bytes.len() - 4 {
            return Err("Invalid native GPU metadata length".into());
        }
        let batch: Batch = serde_json::from_slice(&bytes[4..4 + json_len])
            .map_err(|error| format!("Native GPU metadata: {error}"))?;
        self.submit_batch(batch, &bytes[4 + json_len..], raw_sources)
    }

    pub fn submit_batch(
        &mut self,
        batch: Batch,
        payload: &[u8],
        raw_sources: &std::sync::Mutex<crate::RawSources>,
    ) -> Result<NativeGpuSubmission, String> {
        let started = Instant::now();
        if batch.info {
            return serde_json::to_vec(&self.info())
                .map(NativeGpuSubmission::Complete)
                .map_err(|error| error.to_string());
        }
        if batch.session.is_empty()
            || batch.session.len() > 128
            || batch.passes.len() > 256
            || batch.textures.len() > 512
            || batch.shaders.len() > 128
            || batch.reads.len() > 16
        {
            return Err("Native GPU batch exceeds resource limits".into());
        }
        if batch.release {
            if let Some(session) = self.sessions.remove(&batch.session) {
                self.texture_bytes -= session
                    .textures
                    .values()
                    .map(|texture| texture.bytes)
                    .sum::<u64>();
            }
            return Ok(NativeGpuSubmission::Complete(Vec::new()));
        }
        if !self.sessions.contains_key(&batch.session) && self.sessions.len() >= MAX_SESSIONS {
            return Err("Too many native GPU sessions".into());
        }
        let sources = {
            let mut store = raw_sources
                .lock()
                .map_err(|_| "Native source is unavailable")?;
            let mut sources = HashMap::new();
            for spec in &batch.textures {
                let Some(handle) = &spec.source else {
                    continue;
                };
                if !matches!(
                    spec.format.as_str(),
                    "rgb16uint" | "rgb8unorm" | "rgba8unorm"
                ) || spec.layers != 1
                {
                    return Err("Native source texture format or layers are invalid".into());
                }
                let source = store.get(handle).ok_or("Native source is unavailable")?;
                if source.format.spec_format() != spec.format {
                    return Err("Native source texture format or layers are invalid".into());
                }
                let expected = u64::from(spec.width)
                    * u64::from(spec.height)
                    * source.format.bytes_per_pixel();
                if spec.width != source.width
                    || spec.height != source.height
                    || source.data.len() as u64 != expected
                {
                    return Err("Native source dimensions are invalid".into());
                }
                sources.insert(handle.clone(), source);
            }
            sources
        };
        let mut session = self.sessions.remove(&batch.session).unwrap_or_default();
        self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = self.execute_batch(&mut session, &batch, payload, &sources);
        let validation = pollster::block_on(self.device.pop_error_scope());
        let memory = pollster::block_on(self.device.pop_error_scope());
        let mut result = result.and_then(|submission| match validation.or(memory) {
            Some(error) => Err(format!("Native GPU: {error}")),
            None => Ok(submission),
        });
        if result.is_ok() {
            if !batch.passes.is_empty() {
                self.info.last_frame_ms = started.elapsed().as_secs_f64() * 1000.0;
            }
            match &mut result {
                Ok(NativeGpuSubmission::Complete(bytes)) if batch.include_timing => {
                    bytes.extend_from_slice(&(started.elapsed().as_secs_f64() * 1000.0).to_le_bytes());
                }
                Ok(NativeGpuSubmission::Readback(readback)) => readback.timing.started = started,
                _ => {}
            }
            self.info.rendered_frames += u64::from(!batch.passes.is_empty());
            self.info.rendered_passes += batch.passes.len() as u64;
            self.sessions.insert(batch.session, session);
        } else {
            self.texture_bytes -= session
                .textures
                .values()
                .map(|texture| texture.bytes)
                .sum::<u64>();
            drop(session);
            self.shader_cache
                .retain(|key, _| Arc::strong_count(key) > 1);
        }
        result
    }

    pub fn complete_readback(
        &mut self,
        readback: NativeReadback,
        result: Result<Vec<u8>, String>,
    ) -> Result<Vec<u8>, String> {
        if !self
            .sessions
            .get(&readback.session)
            .is_some_and(|session| Arc::ptr_eq(&session.identity, &readback.identity))
        {
            return result;
        }
        if result.is_ok() {
            if readback.timing.has_passes {
                self.info.last_frame_ms = readback.timing.started.elapsed().as_secs_f64() * 1000.0;
                self.info.last_prepare_ms = readback.timing.prepare_ms;
                self.info.last_gpu_wait_ms = readback.timing.gpu_wait_ms;
                self.info.last_pack_ms = readback.timing.pack_ms;
            }
            let session = self.sessions.get_mut(&readback.session).unwrap();
            let cached_bytes: u64 = session
                .read_buffers
                .iter()
                .flatten()
                .map(|(_, size)| size)
                .sum();
            if cached_bytes + readback.buffer.1 <= MAX_BATCH_BYTES as u64
                && let Some(slot) = session.read_buffers.iter_mut().find(|slot| slot.is_none())
            {
                *slot = Some(readback.buffer);
            }
        }
        // A failed readback drops only its buffer (already unmapped by
        // `read`); the session and its textures stay usable for the next batch.
        result
    }

    fn execute_batch(
        &mut self,
        session: &mut Session,
        batch: &Batch,
        data: &[u8],
        sources: &HashMap<String, Arc<crate::RawSource>>,
    ) -> Result<NativeGpuSubmission, String> {
        let started = Instant::now();
        for id in &batch.delete_textures {
            if let Some(texture) = session.textures.remove(id) {
                self.texture_bytes -= texture.bytes;
            }
        }
        for spec in &batch.shaders {
            if spec.source.len() > 512 * 1024 {
                return Err("Native shader exceeds size limit".into());
            }
            let key = if let Some((key, _)) = self.shader_cache.get_key_value(spec.source.as_str())
            {
                Arc::clone(key)
            } else {
                if self.shader_cache.len() >= 32 {
                    self.shader_cache
                        .retain(|key, _| Arc::strong_count(key) > 1);
                }
                if self.shader_cache.len() >= 32 {
                    return Err("Native shader cache exceeds size limit".into());
                }
                let key: Arc<str> = Arc::from(spec.source.as_str());
                let shader = self.create_shader(&spec.source)?;
                self.shader_cache.insert(Arc::clone(&key), shader);
                key
            };
            session.shaders.insert(spec.id, key);
        }
        if session.shaders.len() > 128 {
            return Err("Native shader cache exceeds size limit".into());
        }
        for spec in &batch.textures {
            if !session.textures.contains_key(&spec.id) && session.textures.len() >= 512 {
                return Err("Native texture cache exceeds size limit".into());
            }
            // Packed RGB8/RGB16 sources arrive without alpha and are expanded here.
            let packed_rgb16 = spec.format == "rgb16uint";
            let packed_rgb8 = spec.format == "rgb8unorm";
            if (packed_rgb16 || packed_rgb8) && spec.layers != 1 {
                return Err("Packed RGB native textures require a single layer".into());
            }
            let format = texture_format(if packed_rgb16 {
                "rgba16uint"
            } else if packed_rgb8 {
                "rgba8unorm"
            } else {
                &spec.format
            })?;
            let bpp = bytes_per_pixel(format);
            let base_size = u64::from(spec.width)
                * u64::from(spec.height)
                * u64::from(spec.layers)
                * u64::from(bpp);
            let mip_levels = if spec.pyramid.is_some() {
                if format != wgpu::TextureFormat::Rgba16Float
                    || spec.layers != 1
                    || spec.source.is_some()
                    || spec.offset.is_some()
                    || spec.length.is_some()
                {
                    return Err("Invalid native source pyramid".into());
                }
                spec.width.max(spec.height).checked_ilog2().unwrap_or(0) + 1
            } else {
                1
            };
            let size = (0..mip_levels)
                .map(|level| {
                    u64::from((spec.width >> level).max(1))
                        * u64::from((spec.height >> level).max(1))
                        * u64::from(spec.layers)
                        * u64::from(bpp)
                })
                .sum::<u64>();
            if spec.width == 0
                || spec.height == 0
                || spec.layers == 0
                || spec.width > self.info.max_texture_dimension
                || spec.height > self.info.max_texture_dimension
                || spec.layers > self.info.max_texture_array_layers
            {
                return Err("Native texture has unsupported dimensions".into());
            }
            let old_size = session
                .textures
                .get(&spec.id)
                .map_or(0, |texture| texture.bytes);
            let use_prepared = self.prepared_source.as_ref().is_some_and(
                |(handle, source_format, flip_y, width, height, _, _)| {
                    spec.source.as_ref() == Some(handle)
                        && source_format.spec_format() == spec.format
                        && spec.flip_y == *flip_y
                        && spec.width == *width
                        && spec.height == *height
                },
            );
            let added = if use_prepared { 0 } else { size };
            if self.texture_bytes - old_size + added > MAX_TEXTURE_BYTES {
                return Err("Native texture memory limit exceeded".into());
            }
            if spec.source.is_some() && (spec.offset.is_some() || spec.length.is_some()) {
                return Err("Native texture needs either a source or byte range".into());
            }
            let source = spec
                .source
                .as_ref()
                .and_then(|handle| sources.get(handle))
                .filter(|_| !use_prepared);
            let input = match (spec.offset, spec.length) {
                (Some(offset), Some(length)) => {
                    let expected = if packed_rgb16 {
                        base_size / 8 * 6
                    } else if packed_rgb8 {
                        base_size / 4 * 3
                    } else {
                        base_size
                    };
                    if length as u64 != expected {
                        return Err(format!(
                            "Texture {} requires {expected} bytes, got {length}",
                            spec.id
                        ));
                    }
                    Some(byte_range(data, offset, length)?)
                }
                (None, None) => None,
                _ => return Err("Native texture needs both offset and length".into()),
            };
            let extent = wgpu::Extent3d {
                width: spec.width,
                height: spec.height,
                depth_or_array_layers: spec.layers,
            };
            let usage = wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT;
            let value = if use_prepared {
                self.prepared_source.take().unwrap().6
            } else {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Darkroom image"),
                    size: extent,
                    mip_level_count: mip_levels,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let expanded;
            let input = match (source, input) {
                (Some(source), _) => match expand_source_for_gpu(source, spec.flip_y).2 {
                    Cow::Owned(owned) => {
                        expanded = owned;
                        Some(expanded.as_slice())
                    }
                    Cow::Borrowed(borrowed) => Some(borrowed),
                },
                (None, Some(input)) if packed_rgb16 => {
                    expanded = expand_rgb16(
                        input,
                        spec.width as usize,
                        spec.height as usize,
                        spec.flip_y,
                    );
                    Some(expanded.as_slice())
                }
                (None, Some(input)) if packed_rgb8 => {
                    expanded = expand_rgb8(
                        input,
                        spec.width as usize,
                        spec.height as usize,
                        spec.flip_y,
                    );
                    Some(expanded.as_slice())
                }
                (None, Some(input)) if spec.flip_y => {
                    expanded = flip_rows(
                        input,
                        spec.width as usize * bpp as usize,
                        spec.height as usize,
                        spec.layers as usize,
                    );
                    Some(expanded.as_slice())
                }
                (None, input) => input,
            };
            if let Some(handle) = &spec.source {
                self.last_uploaded_source = Some(handle.clone());
            }
            if let Some(input) = input {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &value,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    input,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(spec.width * bpp),
                        rows_per_image: Some(spec.height),
                    },
                    extent,
                );
            }
            if let Some(pyramid) = &spec.pyramid {
                let source = session
                    .textures
                    .get(&pyramid.source)
                    .ok_or("Unknown native pyramid source")?;
                if source.layers != 1
                    || !matches!(
                        source.format,
                        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba16Uint
                    )
                    || spec.width != (source.width / 2).max(1)
                    || spec.height != (source.height / 2).max(1)
                    || !pyramid.maximum.is_finite()
                    || pyramid.maximum <= 0.0
                {
                    return Err("Invalid native pyramid source".into());
                }
                self.build_source_pyramid(source, &value, mip_levels, pyramid);
            }
            let view = value.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                array_layer_count: Some(1),
                ..Default::default()
            });
            let array_view = value.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
            session.textures.insert(
                spec.id,
                Texture {
                    value,
                    view,
                    array_view,
                    width: spec.width,
                    height: spec.height,
                    layers: spec.layers,
                    format,
                    bytes: size,
                },
            );
            self.texture_bytes = self.texture_bytes - old_size + added;
        }
        let uniform_alignment = self.device.limits().min_uniform_buffer_offset_alignment as usize;
        let mut uniform_data = Vec::new();
        let mut uniform_ranges = Vec::with_capacity(batch.passes.len());
        for pass in &batch.passes {
            if pass.uniforms.length > self.device.limits().max_uniform_buffer_binding_size as usize
            {
                return Err("Native uniform block too large".into());
            }
            let offset = align(uniform_data.len(), uniform_alignment);
            uniform_data.resize(offset, 0);
            uniform_data.extend_from_slice(byte_range(
                data,
                pass.uniforms.offset,
                pass.uniforms.length,
            )?);
            let length = align(pass.uniforms.length.max(16), 16);
            uniform_data.resize(offset + length, 0);
            uniform_ranges.push((offset as u64, length as u64));
        }
        let uniform_slot = session.uniform_slot;
        if !uniform_data.is_empty() {
            session.uniform_slot = (uniform_slot + 1) % session.uniform_buffers.len();
            reserve_buffer(
                &self.device,
                &mut session.uniform_buffers[uniform_slot],
                uniform_data.len() as u64,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            self.queue.write_buffer(
                &session.uniform_buffers[uniform_slot].as_ref().unwrap().0,
                0,
                &uniform_data,
            );
        }
        let mut pass_groups = Vec::with_capacity(batch.passes.len());
        for pass in &batch.passes {
            let formats = self.validate_pass(session, pass)?;
            let groups = target_groups(&formats, self.info.max_color_attachment_bytes_per_sample);
            let key = session
                .shaders
                .get(&pass.shader)
                .ok_or("Unknown native shader")?;
            let shader = self
                .shader_cache
                .get_mut(key)
                .ok_or("Unknown native shader")?;
            for formats in &groups {
                if !shader.pipelines.contains_key(formats) {
                    if shader.pipelines.len() >= 32 {
                        return Err("Native pipeline cache exceeds size limit".into());
                    }
                    let layout =
                        self.device
                            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                                label: Some("Darkroom pass layout"),
                                bind_group_layouts: &[&shader.layout],
                                push_constant_ranges: &[],
                            });
                    let targets: Vec<_> = formats
                        .iter()
                        .map(|format| {
                            format.map(|format| wgpu::ColorTargetState {
                                format,
                                blend: None,
                                write_mask: wgpu::ColorWrites::ALL,
                            })
                        })
                        .collect();
                    let pipeline =
                        self.device
                            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                                label: Some("Darkroom develop pass"),
                                layout: Some(&layout),
                                vertex: wgpu::VertexState {
                                    module: &self.vertex,
                                    entry_point: Some("main"),
                                    compilation_options: Default::default(),
                                    buffers: &[],
                                },
                                primitive: wgpu::PrimitiveState::default(),
                                depth_stencil: None,
                                multisample: Default::default(),
                                fragment: Some(wgpu::FragmentState {
                                    module: &shader.module,
                                    entry_point: Some("main"),
                                    compilation_options: Default::default(),
                                    targets: &targets,
                                }),
                                multiview: None,
                                cache: None,
                            });
                    shader.pipelines.insert(formats.clone(), pipeline);
                }
            }
            pass_groups.push(groups);
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Darkroom native frame"),
            });
        for (index, pass) in batch.passes.iter().enumerate() {
            let shader = &self.shader_cache[&session.shaders[&pass.shader]];
            let targets: Vec<_> = pass
                .targets
                .iter()
                .map(|id| &session.textures[id])
                .collect();
            let (offset, length) = uniform_ranges[index];
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &session.uniform_buffers[uniform_slot].as_ref().unwrap().0,
                    offset,
                    size: NonZeroU64::new(length),
                }),
            }];
            for ((binding, dimension), id) in shader.textures.iter().zip(&pass.textures) {
                let texture = &session.textures[id];
                entries.push(wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: wgpu::BindingResource::TextureView(
                        if *dimension == wgpu::TextureViewDimension::D2Array {
                            &texture.array_view
                        } else {
                            &texture.view
                        },
                    ),
                });
            }
            if let Some(binding) = shader.sampler_binding {
                entries.push(wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                });
            }
            let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Darkroom pass bindings"),
                layout: &shader.layout,
                entries: &entries,
            });
            for formats in &pass_groups[index] {
                let attachments: Vec<_> = targets
                    .iter()
                    .zip(formats)
                    .map(|(texture, format)| {
                        format.map(|_| wgpu::RenderPassColorAttachment {
                            view: &texture.view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })
                    })
                    .collect();
                let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Darkroom develop pass"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                render.set_pipeline(&shader.pipelines[formats]);
                render.set_bind_group(0, &bindings, &[]);
                render.draw(0..3, 0..1);
            }
        }
        let mut read_size = 0usize;
        let mut output_size = 0usize;
        let mut read_layouts = Vec::with_capacity(batch.reads.len());
        for read in &batch.reads {
            let texture = session
                .textures
                .get(&read.texture)
                .ok_or("Unknown native read texture")?;
            if read.format != "rgba8" && read.format != "bgra8" && read.format != "rgba32f" {
                return Err("Unknown native read format".into());
            }
            if texture.layers != 1 {
                return Err("Cannot read an array texture".into());
            }
            let is_8bit = read.format == "rgba8" || read.format == "bgra8";
            let swap_rb = read.format == "bgra8";
            output_size += texture.width as usize
                * texture.height as usize
                * if is_8bit { 4 } else { 16 };
            if output_size > MAX_BATCH_BYTES {
                return Err("Native output exceeds memory limit".into());
            }
            let row_bytes = texture.width as usize * bytes_per_pixel(texture.format) as usize;
            let padded_row = align(row_bytes, wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
            read_layouts.push(ReadLayout {
                offset: read_size,
                row_bytes,
                padded_row,
                width: texture.width as usize,
                height: texture.height as usize,
                format: texture.format,
                output_bpp: if is_8bit { 4 } else { 16 },
                flip_y: read.flip_y,
                swap_rb,
            });
            read_size += padded_row * texture.height as usize;
        }
        if read_size > MAX_BATCH_BYTES {
            return Err("Native readback exceeds memory limit".into());
        }
        let mut read_buffer = None;
        if read_size > 0 {
            let slot = session
                .read_buffers
                .iter()
                .position(|slot| {
                    slot.as_ref()
                        .is_some_and(|(_, size)| *size >= read_size as u64)
                })
                .or_else(|| session.read_buffers.iter().position(Option::is_some))
                .unwrap_or(0);
            read_buffer = session.read_buffers[slot].take();
            reserve_buffer(
                &self.device,
                &mut read_buffer,
                read_size as u64,
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            );
            for (read, layout) in batch.reads.iter().zip(&read_layouts) {
                let texture = &session.textures[&read.texture];
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture.value,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &read_buffer.as_ref().unwrap().0,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: layout.offset as u64,
                            bytes_per_row: Some(layout.padded_row as u32),
                            rows_per_image: Some(texture.height),
                        },
                    },
                    wgpu::Extent3d {
                        width: texture.width,
                        height: texture.height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        let commands = encoder.finish();
        let prepare_ms = started.elapsed().as_secs_f64() * 1000.0;
        let wait_started = Instant::now();
        let submission = self.queue.submit([commands]);
        if read_size == 0 {
            return Ok(NativeGpuSubmission::Complete(Vec::new()));
        }
        let buffer = read_buffer.unwrap();
        let slice = buffer.0.slice(..read_size as u64);
        let (sender, receiver) = mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        Ok(NativeGpuSubmission::Readback(NativeReadback {
            session: batch.session.clone(),
            identity: Arc::clone(&session.identity),
            device: self.device.clone(),
            buffer,
            submission,
            receiver,
            layouts: read_layouts,
            read_size: read_size as u64,
            output_size,
            timing: ReadbackTiming {
                started,
                wait_started,
                include_timing: batch.include_timing,
                has_passes: !batch.passes.is_empty(),
                prepare_ms,
                gpu_wait_ms: 0.0,
                pack_ms: 0.0,
            },
        }))
    }

    fn build_source_pyramid(
        &mut self,
        source: &Texture,
        destination: &wgpu::Texture,
        levels: u32,
        settings: &SourcePyramid,
    ) {
        let source_is_integer = source.format == wgpu::TextureFormat::Rgba16Uint;
        for pipeline_is_integer in [source_is_integer, false] {
            if self.pyramid_pipelines.contains_key(&pipeline_is_integer) {
                continue;
            }
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("Darkroom linear source reduction"),
                    source: wgpu::ShaderSource::Wgsl(Cow::Owned(
                        SOURCE_PYRAMID.replace(
                            "SOURCE_TYPE",
                            if pipeline_is_integer { "u32" } else { "f32" },
                        ),
                    )),
                });
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("Darkroom source pyramid"),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &self.vertex,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("main"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba16Float,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview: None,
                    cache: None,
                });
            self.pyramid_pipelines.insert(pipeline_is_integer, pipeline);
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Darkroom source pyramid"),
            });
        for level in 0..levels {
            let input = if level == 0 {
                &source.value
            } else {
                destination
            };
            let input_view = input.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level.saturating_sub(1),
                mip_level_count: Some(1),
                ..Default::default()
            });
            let output_view = destination.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let config = [
                (destination.width() >> level).max(1) as f32,
                (destination.height() >> level).max(1) as f32,
                if level == 0 && source_is_integer {
                    settings.maximum
                } else {
                    1.0
                },
                f32::from(level != 0 || settings.linear),
            ];
            let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Darkroom reduction size"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: true,
            });
            {
                let mut mapped = uniform.slice(..).get_mapped_range_mut();
                for (bytes, value) in mapped.chunks_exact_mut(4).zip(config) {
                    bytes.copy_from_slice(&value.to_le_bytes());
                }
            }
            uniform.unmap();
            let pipeline = &self.pyramid_pipelines[&(level == 0 && source_is_integer)];
            let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Darkroom reduction input"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
            let mut render = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Darkroom linear reduction"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &output_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            render.set_pipeline(pipeline);
            render.set_bind_group(0, &bindings, &[]);
            render.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }

    fn validate_pass(
        &self,
        session: &Session,
        pass: &Pass,
    ) -> Result<Vec<wgpu::TextureFormat>, String> {
        let key = session
            .shaders
            .get(&pass.shader)
            .ok_or("Unknown native shader")?;
        let shader = self.shader_cache.get(key).ok_or("Unknown native shader")?;
        if pass.targets.is_empty()
            || pass.targets.len() > self.info.max_color_attachments as usize
            || pass.textures.len() != shader.textures.len()
        {
            return Err(format!(
                "Invalid native pass attachments or textures for shader {}: {} supplied, {} expected",
                pass.shader,
                pass.textures.len(),
                shader.textures.len()
            ));
        }
        let mut size = None;
        let mut formats = Vec::new();
        for id in &pass.targets {
            let texture = session
                .textures
                .get(id)
                .ok_or("Unknown native render target")?;
            let dimensions = (texture.width, texture.height);
            if texture.layers != 1
                || size.is_some_and(|size| size != dimensions)
                || pass.textures.contains(id)
            {
                return Err("Invalid native render target dimensions or feedback loop".into());
            }
            size = Some(dimensions);
            formats.push(texture.format);
        }
        for id in &pass.textures {
            if !session.textures.contains_key(id) {
                return Err(format!("Unknown native source texture {id}"));
            }
        }
        Ok(formats)
    }

    fn create_shader(&self, source: &str) -> Result<Shader, String> {
        let module = naga::front::glsl::Frontend::default()
            .parse(
                &naga::front::glsl::Options::from(naga::ShaderStage::Fragment),
                source,
            )
            .map_err(|error| format!("Native shader GLSL: {}", error.emit_to_string(source)))?;
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        let mut textures = Vec::new();
        let mut sampler_binding = None;
        for (_, global) in module.global_variables.iter() {
            let Some(binding) = &global.binding else {
                continue;
            };
            if binding.group != 0 {
                return Err("Native shader must use descriptor set zero".into());
            }
            let ty = match module.types[global.ty].inner {
                naga::TypeInner::Image {
                    dim: naga::ImageDimension::D2,
                    arrayed,
                    class: naga::ImageClass::Sampled { kind, .. },
                } => {
                    let dimension = if arrayed {
                        wgpu::TextureViewDimension::D2Array
                    } else {
                        wgpu::TextureViewDimension::D2
                    };
                    textures.push((binding.binding, dimension));
                    wgpu::BindingType::Texture {
                        sample_type: match kind {
                            naga::ScalarKind::Uint => wgpu::TextureSampleType::Uint,
                            naga::ScalarKind::Sint => wgpu::TextureSampleType::Sint,
                            _ => wgpu::TextureSampleType::Float { filterable: false },
                        },
                        view_dimension: dimension,
                        multisampled: false,
                    }
                }
                naga::TypeInner::Sampler { comparison: false } => {
                    if sampler_binding.replace(binding.binding).is_some() {
                        return Err("Native shader accepts one shared sampler".into());
                    }
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering)
                }
                _ if binding.binding == 0 => continue,
                _ => return Err("Unsupported native shader resource".into()),
            };
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: binding.binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty,
                count: None,
            });
        }
        textures.sort_by_key(|(binding, _)| *binding);
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Darkroom shader bindings"),
                entries: &entries,
            });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Darkroom GLSL develop shader"),
                source: wgpu::ShaderSource::Naga(Cow::Owned(module)),
            });
        Ok(Shader {
            module,
            layout,
            textures,
            sampler_binding,
            pipelines: HashMap::new(),
        })
    }
}

fn texture_format(name: &str) -> Result<wgpu::TextureFormat, String> {
    Ok(match name {
        "rgba8unorm" => wgpu::TextureFormat::Rgba8Unorm,
        "rgba16uint" => wgpu::TextureFormat::Rgba16Uint,
        "rgba32uint" => wgpu::TextureFormat::Rgba32Uint,
        "rgba16float" => wgpu::TextureFormat::Rgba16Float,
        "rgba32float" => wgpu::TextureFormat::Rgba32Float,
        "r32float" => wgpu::TextureFormat::R32Float,
        _ => return Err(format!("Unknown native texture format {name}")),
    })
}

fn expand_rgb8(input: &[u8], width: usize, height: usize, flip_y: bool) -> Vec<u8> {
    let out_len = input.len() / 3 * 4;
    let mut output: Vec<std::mem::MaybeUninit<u8>> = Vec::with_capacity(out_len);
    // SAFETY: Every byte in `output` is written in the loop below before `assume_init`.
    unsafe { output.set_len(out_len) };
    let rows_per_chunk = (16_384 / width.max(1)).max(1);
    let expand = |(chunk, target): (usize, &mut [std::mem::MaybeUninit<u8>])| {
        let first_row = chunk * rows_per_chunk;
        let rows = target.len() / (width * 4);
        for row in 0..rows {
            let y = first_row + row;
            let source_y = if flip_y { height - 1 - y } else { y };
            let source = &input[source_y * width * 3..(source_y + 1) * width * 3];
            let target = &mut target[row * width * 4..(row + 1) * width * 4];
            for (pixel, rgba) in source.chunks_exact(3).zip(target.chunks_exact_mut(4)) {
                rgba[0].write(pixel[0]);
                rgba[1].write(pixel[1]);
                rgba[2].write(pixel[2]);
                rgba[3].write(0xff);
            }
        }
    };
    if input.len() >= 1 << 20
        && let Some(pool) = crate::compute::pool()
    {
        pool.install(|| {
            output
                .par_chunks_mut(width * 4 * rows_per_chunk)
                .enumerate()
                .for_each(expand)
        });
    } else {
        output
            .chunks_mut(width * 4 * rows_per_chunk)
            .enumerate()
            .for_each(expand);
    }
    let mut output = std::mem::ManuallyDrop::new(output);
    // SAFETY: Every element was initialized above and MaybeUninit<u8> has identical layout to u8.
    unsafe { Vec::from_raw_parts(output.as_mut_ptr().cast::<u8>(), output.len(), output.capacity()) }
}

fn flip_rows(input: &[u8], row_bytes: usize, height: usize, layers: usize) -> Vec<u8> {
    let mut output: Vec<std::mem::MaybeUninit<u8>> = Vec::with_capacity(input.len());
    // SAFETY: Every byte in `output` is written below before converting to `Vec<u8>`.
    unsafe { output.set_len(input.len()) };
    let layer_bytes = row_bytes * height;
    for layer in 0..layers {
        let source_layer = &input[layer * layer_bytes..(layer + 1) * layer_bytes];
        let target_layer = &mut output[layer * layer_bytes..(layer + 1) * layer_bytes];
        let flip = |(y, target): (usize, &mut [std::mem::MaybeUninit<u8>])| {
            let source_y = height - 1 - y;
            let src = &source_layer[source_y * row_bytes..(source_y + 1) * row_bytes];
            // SAFETY: `&[u8]` and `&[MaybeUninit<u8>]` have identical layout.
            let src_uninit = unsafe {
                std::slice::from_raw_parts(src.as_ptr().cast::<std::mem::MaybeUninit<u8>>(), src.len())
            };
            target.copy_from_slice(src_uninit);
        };
        if layer_bytes >= 1 << 20
            && let Some(pool) = crate::compute::pool()
        {
            pool.install(|| {
                target_layer
                    .par_chunks_mut(row_bytes)
                    .enumerate()
                    .for_each(flip)
            });
        } else {
            target_layer
                .chunks_mut(row_bytes)
                .enumerate()
                .for_each(flip);
        }
    }
    let mut output = std::mem::ManuallyDrop::new(output);
    // SAFETY: Every element was initialized above and MaybeUninit<u8> has identical layout to u8.
    unsafe { Vec::from_raw_parts(output.as_mut_ptr().cast::<u8>(), output.len(), output.capacity()) }
}

fn expand_rgb16(input: &[u8], width: usize, height: usize, flip_y: bool) -> Vec<u8> {
    let out_len = input.len() / 6 * 8;
    let mut output: Vec<std::mem::MaybeUninit<u8>> = Vec::with_capacity(out_len);
    // SAFETY: Every byte in `output` is written in the loop below before converting to `Vec<u8>`.
    unsafe { output.set_len(out_len) };
    let rows_per_chunk = (16_384 / width.max(1)).max(1);
    let expand = |(chunk, target): (usize, &mut [std::mem::MaybeUninit<u8>])| {
        let first_row = chunk * rows_per_chunk;
        let rows = target.len() / (width * 8);
        for row in 0..rows {
            let y = first_row + row;
            let source_y = if flip_y { height - 1 - y } else { y };
            let source = &input[source_y * width * 6..(source_y + 1) * width * 6];
            let target = &mut target[row * width * 8..(row + 1) * width * 8];
            for (pixel, rgba) in source.chunks_exact(6).zip(target.chunks_exact_mut(8)) {
                rgba[0].write(pixel[0]);
                rgba[1].write(pixel[1]);
                rgba[2].write(pixel[2]);
                rgba[3].write(pixel[3]);
                rgba[4].write(pixel[4]);
                rgba[5].write(pixel[5]);
                rgba[6].write(0xff);
                rgba[7].write(0xff);
            }
        }
    };
    if input.len() >= 1 << 20
        && let Some(pool) = crate::compute::pool()
    {
        pool.install(|| {
            output
                .par_chunks_mut(width * 8 * rows_per_chunk)
                .enumerate()
                .for_each(expand)
        });
    } else {
        output
            .chunks_mut(width * 8 * rows_per_chunk)
            .enumerate()
            .for_each(expand);
    }
    let mut output = std::mem::ManuallyDrop::new(output);
    // SAFETY: Every element was initialized above and MaybeUninit<u8> has identical layout to u8.
    unsafe { Vec::from_raw_parts(output.as_mut_ptr().cast::<u8>(), output.len(), output.capacity()) }
}

fn bytes_per_pixel(format: wgpu::TextureFormat) -> u32 {
    match format {
        wgpu::TextureFormat::Rgba16Uint | wgpu::TextureFormat::Rgba16Float => 8,
        wgpu::TextureFormat::Rgba32Uint | wgpu::TextureFormat::Rgba32Float => 16,
        _ => 4,
    }
}

fn byte_range(data: &[u8], offset: usize, length: usize) -> Result<&[u8], String> {
    data.get(
        offset
            ..offset
                .checked_add(length)
                .ok_or("Native buffer range overflow")?,
    )
    .ok_or_else(|| "Native buffer range is outside the batch".into())
}

fn align(value: usize, alignment: usize) -> usize {
    value.div_ceil(alignment) * alignment
}

fn reserve_buffer(
    device: &wgpu::Device,
    slot: &mut Option<(wgpu::Buffer, u64)>,
    size: u64,
    usage: wgpu::BufferUsages,
) {
    if slot.as_ref().is_none_or(|(_, allocated)| *allocated < size) {
        *slot = Some((
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Darkroom frame buffer"),
                size,
                usage,
                mapped_at_creation: false,
            }),
            size,
        ));
    }
}

fn convert_pixels(
    source: &[u8],
    destination: &mut [u8],
    format: wgpu::TextureFormat,
    output_bpp: usize,
    swap_rb: bool,
) {
    if format == wgpu::TextureFormat::Rgba8Unorm && output_bpp == 4 {
        if swap_rb {
            for (input, output) in source.chunks_exact(4).zip(destination.chunks_exact_mut(4)) {
                output[0] = input[2];
                output[1] = input[1];
                output[2] = input[0];
                output[3] = 255;
            }
        } else {
            destination.copy_from_slice(source);
        }
        return;
    }
    if format == wgpu::TextureFormat::Rgba32Float && output_bpp == 16 {
        destination.copy_from_slice(source);
        return;
    }
    let bpp = bytes_per_pixel(format) as usize;
    for (input, output) in source
        .chunks_exact(bpp)
        .zip(destination.chunks_exact_mut(output_bpp))
    {
        for channel in 0..4 {
            let value = match format {
                wgpu::TextureFormat::Rgba16Float => half::f16::from_bits(u16::from_le_bytes(
                    input[channel * 2..channel * 2 + 2].try_into().unwrap(),
                ))
                .to_f32(),
                wgpu::TextureFormat::Rgba16Uint => {
                    u16::from_le_bytes(input[channel * 2..channel * 2 + 2].try_into().unwrap())
                        as f32
                }
                wgpu::TextureFormat::Rgba32Uint => {
                    u32::from_le_bytes(input[channel * 4..channel * 4 + 4].try_into().unwrap())
                        as f32
                }
                wgpu::TextureFormat::Rgba32Float => {
                    f32::from_le_bytes(input[channel * 4..channel * 4 + 4].try_into().unwrap())
                }
                wgpu::TextureFormat::R32Float if channel == 0 => {
                    f32::from_le_bytes(input.try_into().unwrap())
                }
                wgpu::TextureFormat::R32Float => {
                    if channel == 3 {
                        1.0
                    } else {
                        0.0
                    }
                }
                _ => input[channel] as f32 / 255.0,
            };
            let dst_ch = if swap_rb && output_bpp == 4 {
                match channel {
                    0 => 2,
                    2 => 0,
                    c => c,
                }
            } else {
                channel
            };
            if output_bpp == 4 {
                output[dst_ch] = if dst_ch == 3 && swap_rb {
                    255
                } else {
                    (value.clamp(0.0, 1.0) * 255.0).round() as u8
                };
            } else {
                output[channel * 4..channel * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
}

fn target_groups(
    formats: &[wgpu::TextureFormat],
    limit: u32,
) -> Vec<Vec<Option<wgpu::TextureFormat>>> {
    let mut groups = Vec::new();
    let mut current = vec![None; formats.len()];
    let mut used = 0;
    for (index, format) in formats.iter().enumerate() {
        let bytes = bytes_per_pixel(*format);
        if used > 0 && used + bytes > limit {
            groups.push(current);
            current = vec![None; formats.len()];
            used = 0;
        }
        current[index] = Some(*format);
        used += bytes;
    }
    groups.push(current);
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RawSource, RawSources};
    use serde_json::json;
    use std::sync::Mutex;

    fn gpu_or_skip() -> Option<NativeGpu> {
        match NativeGpu::new() {
            Ok(gpu) => Some(gpu),
            Err(error) if error.starts_with("Native GPU unavailable:") => {
                eprintln!("Skipping native GPU test without an adapter: {error}");
                None
            }
            Err(error) => panic!("Could not create native GPU for test: {error}"),
        }
    }

    fn request(textures: Vec<serde_json::Value>, reads: serde_json::Value, data: &[u8]) -> Vec<u8> {
        let metadata = serde_json::to_vec(&json!({
            "session": "test",
            "textures": textures,
            "reads": reads,
        }))
        .unwrap();
        let mut bytes = Vec::with_capacity(4 + metadata.len() + data.len());
        bytes.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&metadata);
        bytes.extend_from_slice(data);
        bytes
    }

    fn byte_texture(data: &[u8]) -> serde_json::Value {
        json!({
            "id": 1, "width": 3, "height": 2, "layers": 1, "format": "rgb16uint",
            "offset": 0, "length": data.len(),
        })
    }

    #[test]
    fn byte_and_handle_uploads_read_back_identically() {
        let Some(mut gpu) = gpu_or_skip() else { return };
        let pixels: Vec<u8> = (1_u16..=18).flat_map(u16::to_le_bytes).collect();
        let mut flipped = pixels[18..].to_vec();
        flipped.extend_from_slice(&pixels[..18]);
        let mut sources = RawSources::default();
        sources.insert(
            "source".into(),
            RawSource {
                width: 3,
                height: 2,
                format: crate::NativeSourceFormat::Rgb16,
                data: pixels,
            },
        );
        let sources = Mutex::new(sources);

        let byte_upload = request(
            vec![byte_texture(&flipped)],
            json!([{"texture": 1, "format": "rgba32f"}]),
            &flipped,
        );
        let byte_result = gpu.execute(&byte_upload, &sources).unwrap();
        let source = sources.lock().unwrap().get("source").unwrap();
        gpu.prepare_source("source".into(), &source, true).unwrap();
        assert_eq!(gpu.info().texture_bytes, 2 * 3 * 2 * 8);
        let handle_upload = request(
            vec![json!({
                "id": 1, "width": 3, "height": 2, "layers": 1, "format": "rgb16uint",
                "source": "source", "flipY": true,
            })],
            json!([{"texture": 1, "format": "rgba32f"}]),
            &[],
        );
        let handle_result = gpu.execute(&handle_upload, &sources).unwrap();
        assert_eq!(byte_result, handle_result);
        assert!(gpu.prepared_source.is_none());
        assert_eq!(gpu.info().texture_bytes, 3 * 2 * 8);
    }

    #[test]
    fn missing_source_handle_returns_exact_error() {
        let Some(mut gpu) = gpu_or_skip() else { return };
        let sources = Mutex::new(RawSources::default());
        let pixels: Vec<u8> = (1_u16..=18).flat_map(u16::to_le_bytes).collect();
        let initial = request(vec![byte_texture(&pixels)], json!([]), &pixels);
        gpu.execute(&initial, &sources).unwrap();
        let upload = request(
            vec![json!({
                "id": 2, "width": 3, "height": 2, "layers": 1, "format": "rgb16uint",
                "source": "missing",
            })],
            json!([]),
            &[],
        );
        assert_eq!(
            gpu.execute(&upload, &sources).unwrap_err(),
            "Native source is unavailable"
        );
        let readback = request(vec![], json!([{"texture": 1, "format": "rgba32f"}]), &[]);
        assert_eq!(gpu.execute(&readback, &sources).unwrap().len(), 3 * 2 * 16);
    }

    #[test]
    fn rgb8_and_flipped_rgba8_uploads_read_back_identically() {
        let Some(mut gpu) = gpu_or_skip() else { return };
        let sources = Mutex::new(RawSources::default());
        let rgb8: Vec<u8> = (1_u8..=18).collect();
        let mut expected_rgba = Vec::with_capacity(24);
        for row in [1, 0] {
            for pixel in rgb8[row * 9..(row + 1) * 9].chunks_exact(3) {
                expected_rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
        }
        let mut unflipped_rgba = Vec::with_capacity(24);
        for pixel in rgb8.chunks_exact(3) {
            unflipped_rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
        let rgb8_upload = request(
            vec![json!({
                "id": 1, "width": 3, "height": 2, "layers": 1, "format": "rgb8unorm",
                "flipY": true, "offset": 0, "length": rgb8.len(),
            })],
            json!([{"texture": 1, "format": "rgba8"}]),
            &rgb8,
        );
        let rgba8_upload = request(
            vec![json!({
                "id": 2, "width": 3, "height": 2, "layers": 1, "format": "rgba8unorm",
                "flipY": true, "offset": 0, "length": unflipped_rgba.len(),
            })],
            json!([{"texture": 2, "format": "rgba8"}]),
            &unflipped_rgba,
        );
        assert_eq!(gpu.execute(&rgb8_upload, &sources).unwrap(), expected_rgba);
        assert_eq!(gpu.execute(&rgba8_upload, &sources).unwrap(), expected_rgba);

        let mut handle_sources = RawSources::default();
        handle_sources.insert(
            "rgb8".into(),
            RawSource {
                width: 3,
                height: 2,
                format: crate::NativeSourceFormat::Rgb8,
                data: rgb8,
            },
        );
        handle_sources.insert(
            "rgba8".into(),
            RawSource {
                width: 3,
                height: 2,
                format: crate::NativeSourceFormat::Rgba8,
                data: unflipped_rgba,
            },
        );
        let handle_sources = Mutex::new(handle_sources);
        let rgb8_src = handle_sources.lock().unwrap().get("rgb8").unwrap();
        gpu.prepare_source("rgb8".into(), &rgb8_src, true).unwrap();
        let rgb8_handle_req = request(
            vec![json!({
                "id": 3, "width": 3, "height": 2, "layers": 1, "format": "rgb8unorm",
                "source": "rgb8", "flipY": true,
            })],
            json!([{"texture": 3, "format": "rgba8"}]),
            &[],
        );
        let rgba8_handle_req = request(
            vec![json!({
                "id": 4, "width": 3, "height": 2, "layers": 1, "format": "rgba8unorm",
                "source": "rgba8", "flipY": true,
            })],
            json!([{"texture": 4, "format": "rgba8"}]),
            &[],
        );
        assert_eq!(
            gpu.execute(&rgb8_handle_req, &handle_sources).unwrap(),
            expected_rgba
        );
        assert!(gpu.prepared_source.is_none());
        assert_eq!(
            gpu.execute(&rgba8_handle_req, &handle_sources).unwrap(),
            expected_rgba
        );
    }
}
