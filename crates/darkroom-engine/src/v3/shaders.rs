use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const MAX_GPU_MASK_LAYERS: usize = 8;
pub const MAX_POINT_COLOR_SAMPLES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniformType {
    Float,
    Int,
    Uint,
    Bool,
    Vec2,
    Vec3,
    Vec4,
    IVec2,
    IVec3,
    IVec4,
    UVec2,
    UVec3,
    UVec4,
    Mat2,
    Mat3,
    Mat4,
}

impl UniformType {
    fn from_glsl(s: &str) -> Option<(Self, usize, usize, usize)> {
        Some(match s {
            "float" => (Self::Float, 4, 4, 1),
            "int" => (Self::Int, 4, 4, 1),
            "uint" => (Self::Uint, 4, 4, 1),
            "bool" => (Self::Bool, 4, 4, 1),
            "vec2" => (Self::Vec2, 8, 8, 2),
            "ivec2" => (Self::IVec2, 8, 8, 2),
            "uvec2" => (Self::UVec2, 8, 8, 2),
            "vec3" => (Self::Vec3, 16, 12, 3),
            "ivec3" => (Self::IVec3, 16, 12, 3),
            "uvec3" => (Self::UVec3, 16, 12, 3),
            "vec4" => (Self::Vec4, 16, 16, 4),
            "ivec4" => (Self::IVec4, 16, 16, 4),
            "uvec4" => (Self::UVec4, 16, 16, 4),
            "mat2" => (Self::Mat2, 16, 32, 4),
            "mat3" => (Self::Mat3, 16, 48, 9),
            "mat4" => (Self::Mat4, 16, 64, 16),
            _ => return None,
        })
    }

    fn is_int(self) -> bool {
        matches!(
            self,
            Self::Bool | Self::Int | Self::IVec2 | Self::IVec3 | Self::IVec4
        )
    }

    fn is_uint(self) -> bool {
        matches!(self, Self::Uint | Self::UVec2 | Self::UVec3 | Self::UVec4)
    }

    fn matrix_cols(self) -> usize {
        match self {
            Self::Mat2 => 2,
            Self::Mat3 => 3,
            Self::Mat4 => 4,
            _ => 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NativeUniform {
    pub name: String,
    pub ty: UniformType,
    pub offset: usize,
    pub count: usize,
    pub stride: usize,
    pub components: usize,
}

#[derive(Clone, Debug)]
pub struct TranslatedShader {
    pub source: String,
    pub uniforms: HashMap<String, NativeUniform>,
    pub texture_names: Vec<String>,
    pub uniform_buffer_size: usize,
}

impl TranslatedShader {
    pub fn new_uniform_buffer(&self) -> Vec<u8> {
        vec![0u8; self.uniform_buffer_size]
    }

    pub fn set_f32(&self, buf: &mut [u8], name: &str, v: f32) {
        self.write_f32_slice(buf, name, &[v]);
    }

    pub fn set_i32(&self, buf: &mut [u8], name: &str, v: i32) {
        self.write_i32_slice(buf, name, &[v]);
    }

    pub fn set_vec2(&self, buf: &mut [u8], name: &str, x: f32, y: f32) {
        self.write_f32_slice(buf, name, &[x, y]);
    }

    pub fn set_ivec2(&self, buf: &mut [u8], name: &str, x: i32, y: i32) {
        self.write_i32_slice(buf, name, &[x, y]);
    }

    pub fn set_vec3(&self, buf: &mut [u8], name: &str, v: [f32; 3]) {
        self.write_f32_slice(buf, name, &v);
    }

    pub fn set_vec4(&self, buf: &mut [u8], name: &str, v: [f32; 4]) {
        self.write_f32_slice(buf, name, &v);
    }

    pub fn set_mat3(&self, buf: &mut [u8], name: &str, v: &[f32; 9]) {
        self.write_f32_slice(buf, name, v);
    }

    pub fn write_f32_slice(&self, buf: &mut [u8], name: &str, values: &[f32]) {
        let Some(u) = self.uniforms.get(name) else {
            return;
        };
        let cols = u.ty.matrix_cols();
        let max_vals = u.count * u.components;
        for (idx, &val) in values.iter().take(max_vals).enumerate() {
            let elem = idx / u.components;
            let comp = idx % u.components;
            let comp_off = if cols > 0 {
                (comp / cols) * 16 + (comp % cols) * 4
            } else {
                comp * 4
            };
            let off = u.offset + elem * u.stride + comp_off;
            if off + 4 <= buf.len() {
                if u.ty.is_int() {
                    buf[off..off + 4].copy_from_slice(&(val as i32).to_le_bytes());
                } else if u.ty.is_uint() {
                    buf[off..off + 4].copy_from_slice(&(val as u32).to_le_bytes());
                } else {
                    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
                }
            }
        }
    }

    pub fn write_i32_slice(&self, buf: &mut [u8], name: &str, values: &[i32]) {
        let Some(u) = self.uniforms.get(name) else {
            return;
        };
        let max_vals = u.count * u.components;
        for (idx, &val) in values.iter().take(max_vals).enumerate() {
            let elem = idx / u.components;
            let comp = idx % u.components;
            let off = u.offset + elem * u.stride + comp * 4;
            if off + 4 <= buf.len() {
                if u.ty.is_int() {
                    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
                } else if u.ty.is_uint() {
                    buf[off..off + 4].copy_from_slice(&(val as u32).to_le_bytes());
                } else {
                    buf[off..off + 4].copy_from_slice(&(val as f32).to_le_bytes());
                }
            }
        }
    }
}

fn align_up(v: usize, a: usize) -> usize {
    (v + a - 1) / a * a
}

fn preprocess_glsl(source: &str) -> String {
    let mut defined = HashSet::<String>::new();
    let mut branches: Vec<(bool, bool, bool)> = Vec::new();
    let mut lines = Vec::new();
    let mut active = true;
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('#') {
            let mut parts = rest.splitn(2, char::is_whitespace);
            let kind = parts.next().unwrap_or("");
            let arg = parts.next().unwrap_or("").trim();
            match kind {
                "version" => continue,
                "define" => {
                    if active {
                        if let Some(sym) = arg.split_whitespace().next() {
                            defined.insert(sym.to_owned());
                        }
                        lines.push(line);
                    }
                    continue;
                }
                "ifdef" | "ifndef" => {
                    let sym = arg.split_whitespace().next().unwrap_or("");
                    let cond = defined.contains(sym) == (kind == "ifdef");
                    branches.push((active, cond, false));
                    active = active && cond;
                    continue;
                }
                "else" => {
                    if let Some(last) = branches.last_mut() {
                        last.2 = true;
                        active = last.0 && !last.1;
                    }
                    continue;
                }
                "endif" => {
                    if let Some(last) = branches.pop() {
                        active = last.0;
                    }
                    continue;
                }
                _ => {}
            }
        }
        if active {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// Translates WebGL2 GLSL ES 300 fragment shader into `#version 450` Vulkan GLSL
/// with std140 UBO at `(set=0, binding=0)` and separate textures + shared sampler,
/// matching `lib/develop/v3/native-shader.ts` verbatim.
pub fn translate_native_fragment_shader(source: &str) -> TranslatedShader {
    let preprocessed = preprocess_glsl(source);
    let mut uniforms = HashMap::new();
    let mut texture_names = Vec::new();
    let mut declarations = Vec::new();
    let mut members = Vec::new();
    let mut aliases = Vec::new();
    let mut bytes = 0usize;
    let mut body_lines = Vec::new();

    for line in preprocessed.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("precision ") && trimmed.ends_with(';') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("uniform ")
            && let Some(decl) = rest.strip_suffix(';')
        {
            let mut tokens: Vec<&str> = decl.split_whitespace().collect();
            if tokens
                .first()
                .is_some_and(|t| matches!(*t, "highp" | "mediump" | "lowp"))
            {
                tokens.remove(0);
            }
            if tokens.len() == 2 {
                let glsl_type = tokens[0];
                let raw_name = tokens[1];
                let (name, array_count) = if let Some(idx) = raw_name.find('[') {
                    let count_str = &raw_name[idx + 1..raw_name.len() - 1];
                    (&raw_name[..idx], count_str.parse::<usize>().ok())
                } else {
                    (raw_name, None)
                };
                if let Some((prefix, dim)) = parse_sampler_type(glsl_type) {
                    let binding = texture_names.len() + 1;
                    let tex_name = format!("nativeTexture{binding}");
                    texture_names.push(name.to_owned());
                    declarations.push(format!(
                        "layout(set = 0, binding = {binding}) uniform {prefix}texture{dim} {tex_name};"
                    ));
                    aliases.push(format!(
                        "#define {name} {glsl_type}({tex_name}, nativeSampler)"
                    ));
                    continue;
                }
                if let Some((ty, alignment, size, components)) = UniformType::from_glsl(glsl_type) {
                    let count = array_count.unwrap_or(1);
                    let offset = align_up(bytes, if array_count.is_some() { 16 } else { alignment });
                    let stride = if array_count.is_some() {
                        align_up(size, 16)
                    } else {
                        size
                    };
                    uniforms.insert(
                        name.to_owned(),
                        NativeUniform {
                            name: name.to_owned(),
                            ty,
                            offset,
                            count,
                            stride,
                            components,
                        },
                    );
                    bytes = offset + stride * count;
                    let member_ty = if glsl_type == "bool" {
                        "int"
                    } else {
                        glsl_type
                    };
                    let suffix = array_count.map_or(String::new(), |c| format!("[{c}]"));
                    members.push(format!("  {member_ty} {name}{suffix};"));
                    if glsl_type == "bool" {
                        aliases.push(format!("#define {name} (nativeUniforms.{name} != 0)"));
                    } else {
                        aliases.push(format!("#define {name} nativeUniforms.{name}"));
                    }
                    continue;
                }
            }
        }
        body_lines.push(line.to_owned());
    }

    let full_body = body_lines.join("\n");
    let mut next_in = 0usize;
    let mut next_out = 0usize;
    let mut final_lines = Vec::with_capacity(body_lines.len());
    for line in &body_lines {
        let trimmed = line.trim();
        if (trimmed.starts_with("in ") || trimmed.starts_with("out ")) && trimmed.ends_with(';') {
            let tokens: Vec<&str> = trimmed[..trimmed.len() - 1].split_whitespace().collect();
            if tokens.len() == 3 {
                let dir = tokens[0];
                let ty = tokens[1];
                let name = tokens[2];
                if dir == "in" && count_identifier_occurrences(&full_body, name) <= 1 {
                    continue;
                }
                let loc = if dir == "in" {
                    let l = next_in;
                    next_in += 1;
                    l
                } else {
                    let l = next_out;
                    next_out += 1;
                    l
                };
                final_lines.push(format!("layout(location = {loc}) {dir} {ty} {name};"));
                continue;
            }
        }
        final_lines.push(line.clone());
    }

    let sampler_binding = texture_names.len() + 1;
    if members.is_empty() {
        members.push("  float nativeUnused;".into());
    }
    let mut out = Vec::new();
    out.push("#version 450".to_owned());
    out.push("layout(std140, set = 0, binding = 0) uniform NativeUniforms {".to_owned());
    out.extend(members);
    out.push("} nativeUniforms;".to_owned());
    out.extend(declarations);
    out.push(format!(
        "layout(set = 0, binding = {sampler_binding}) uniform sampler nativeSampler;"
    ));
    out.extend(aliases);
    out.extend(final_lines);

    TranslatedShader {
        source: out.join("\n"),
        uniforms,
        texture_names,
        uniform_buffer_size: align_up(bytes, 16).max(16),
    }
}

fn parse_sampler_type(s: &str) -> Option<(&'static str, &'static str)> {
    match s {
        "sampler2D" => Some(("", "2D")),
        "usampler2D" => Some(("u", "2D")),
        "isampler2D" => Some(("i", "2D")),
        "sampler2DArray" => Some(("", "2DArray")),
        "usampler2DArray" => Some(("u", "2DArray")),
        "isampler2DArray" => Some(("i", "2DArray")),
        _ => None,
    }
}

fn count_identifier_occurrences(haystack: &str, ident: &str) -> usize {
    let bytes = haystack.as_bytes();
    let needle = ident.as_bytes();
    if needle.is_empty() || needle.len() > bytes.len() {
        return 0;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !is_word(bytes[i - 1]);
            let after_ok = i + needle.len() == bytes.len() || !is_word(bytes[i + needle.len()]);
            if before_ok && after_ok {
                count += 1;
                i += needle.len();
                continue;
            }
        }
        i += 1;
    }
    count
}

pub struct ShaderBank {
    pub pointwise_float: TranslatedShader,
    pub pointwise_float_pyramid: TranslatedShader,
    pub pointwise_int: TranslatedShader,
    pub pointwise_int_pyramid: TranslatedShader,
    pub spatial: TranslatedShader,
    pub post_crop: TranslatedShader,
    pub encode: TranslatedShader,
}

pub fn shader_bank() -> &'static ShaderBank {
    static BANK: OnceLock<ShaderBank> = OnceLock::new();
    BANK.get_or_init(|| {
        let with_defines = |src: &str, defs: &str| {
            src.replacen("#version 300 es\n", &format!("#version 300 es\n{defs}"), 1)
        };
        ShaderBank {
            pointwise_float: translate_native_fragment_shader(POINTWISE_GLSL),
            pointwise_float_pyramid: translate_native_fragment_shader(&with_defines(
                POINTWISE_GLSL,
                "#define NATIVE_SOURCE_PYRAMID\n",
            )),
            pointwise_int: translate_native_fragment_shader(&with_defines(
                POINTWISE_GLSL,
                "#define INTEGER_SOURCE\n",
            )),
            pointwise_int_pyramid: translate_native_fragment_shader(&with_defines(
                POINTWISE_GLSL,
                "#define INTEGER_SOURCE\n#define NATIVE_SOURCE_PYRAMID\n",
            )),
            spatial: translate_native_fragment_shader(SPATIAL_GLSL),
            post_crop: translate_native_fragment_shader(POST_CROP_GLSL),
            encode: translate_native_fragment_shader(ENCODE_GLSL),
        }
    })
}

const POINTWISE_GLSL: &str = r#"#version 300 es
precision highp float;
#ifdef INTEGER_SOURCE
precision highp usampler2D;
uniform highp usampler2D uSource;
#else
precision highp sampler2D;
uniform sampler2D uSource;
#endif
uniform bool uIdentityGeometry;
uniform bool uGeometryValid;
uniform vec2 uRegionOrigin;
uniform vec2 uFullOutputSize;
uniform vec2 uLoupeCenter;
uniform float uLoupeZoom;
uniform vec4 uUserCrop;
uniform mat3 uUprightInverse;
uniform mat3 uManualInverse;
uniform float uUserCos;
uniform float uUserSin;
uniform float uUserAspect;
uniform int uUserQuarterTurns;
uniform bool uUserFlipX;
uniform bool uUserFlipY;
uniform float uOpticsK1;
uniform int uExifOrientation;
uniform sampler2D uCurves;
uniform ivec2 uOutputSize;
uniform int uTransfer;
uniform float uSourceMaximum;
uniform vec2 uSourceSize;
#ifdef NATIVE_SOURCE_PYRAMID
uniform sampler2D uSourcePyramid;
uniform bool uSourceReductionEnabled;
uniform float uSourceReduction;
uniform int uSourcePyramidLevels;
int sourcePyramidLevel = -1;
#endif
uniform float uCurvesIdentity;
uniform vec3 uWhiteBalance;
uniform vec3 uChannelScale;
uniform mat3 uCalibration;
uniform float uCalibrationExposure;
uniform float uExposure;
uniform float uContrast;
uniform float uHighlights;
uniform float uShadows;
uniform float uWhites;
uniform float uBlacks;
uniform float uVibrance;
uniform float uSaturation;
uniform float uDenoiseLuminance;
uniform float uDenoiseDetail;
uniform float uDenoiseContrast;
uniform float uDenoiseColor;
uniform float uDenoiseColorDetail;
uniform float uDenoiseColorSmoothness;
uniform sampler2D uLocalAdjustments;
uniform highp sampler2DArray uMaskCoverage;
uniform int uMaskCount;
uniform vec4 uMaskValues[40];
uniform float uLocalEnabled;
uniform int uPointColorCount;
uniform float uPointColorEnabled[8];
uniform float uPointColorHue[8];
uniform float uPointColorSaturation[8];
uniform float uPointColorLuminance[8];
uniform float uPointColorHueRange[8];
uniform float uPointColorSaturationRange[8];
uniform float uPointColorLuminanceRange[8];
uniform float uPointColorFalloff[8];
uniform float uPointColorHueShift[8];
uniform float uPointColorSaturationShift[8];
uniform float uPointColorLuminanceShift[8];
uniform float uMixerHue[8];
uniform float uMixerSaturation[8];
uniform float uMixerLuminance[8];
uniform float uMixerEnabled;
uniform float uMonochromeEnabled;
uniform float uMonochromeMixer[8];
uniform float uGradingShadowsHue;
uniform float uGradingShadowsSaturation;
uniform float uGradingShadowsLuminance;
uniform float uGradingMidtonesHue;
uniform float uGradingMidtonesSaturation;
uniform float uGradingMidtonesLuminance;
uniform float uGradingHighlightsHue;
uniform float uGradingHighlightsSaturation;
uniform float uGradingHighlightsLuminance;
uniform float uGradingBalance;
uniform float uGradingBlending;
layout(location = 0) out vec4 outColor;
layout(location = 1) out vec4 outToneInput;
layout(location = 2) out vec4 outPointColorInput;

float luminance(vec3 color) {
  return dot(color, vec3(0.2126, 0.7152, 0.0722));
}

float boundedSmoothstep(float minimum, float maximum, float value) {
  if (minimum == maximum) return value < minimum ? 0.0 : 1.0;
  float position = clamp((value - minimum) / (maximum - minimum), 0.0, 1.0);
  return position * position * (3.0 - 2.0 * position);
}

float decodeSrgb(float value) {
  float bounded = clamp(value, 0.0, 1.0);
  return bounded <= 0.04045
    ? bounded / 12.92
    : pow((bounded + 0.055) / 1.055, 2.4);
}

vec3 decodedSourceTexel(ivec2 pixel) {
#ifdef NATIVE_SOURCE_PYRAMID
  if (sourcePyramidLevel >= 0) return texelFetch(uSourcePyramid, pixel, sourcePyramidLevel).rgb;
#endif
#ifdef INTEGER_SOURCE
  vec3 decoded = vec3(texelFetch(uSource, pixel, 0).rgb) / uSourceMaximum;
#else
  vec3 decoded = texelFetch(uSource, pixel, 0).rgb;
#endif
  if (uTransfer == 0) {
    decoded = vec3(
      decodeSrgb(decoded.r),
      decodeSrgb(decoded.g),
      decodeSrgb(decoded.b)
    );
  }
  return decoded;
}

vec3 sourceColor(vec2 uv) {
  ivec2 size = textureSize(uSource, 0);
#ifdef NATIVE_SOURCE_PYRAMID
  if (sourcePyramidLevel >= 0) size = textureSize(uSourcePyramid, sourcePyramidLevel);
#endif
  vec2 coordinate = clamp(
    uv * vec2(size) - 0.5,
    vec2(0.0),
    vec2(size - 1)
  );
  ivec2 low = ivec2(floor(coordinate));
  ivec2 high = min(low + 1, size - 1);
  vec2 fraction = coordinate - vec2(low);
  vec3 top = mix(
    decodedSourceTexel(ivec2(low.x, low.y)),
    decodedSourceTexel(ivec2(high.x, low.y)),
    fraction.x
  );
  vec3 bottom = mix(
    decodedSourceTexel(ivec2(low.x, high.y)),
    decodedSourceTexel(ivec2(high.x, high.y)),
    fraction.x
  );
  vec3 decoded = mix(top, bottom, fraction.y);
  vec3 balanced = decoded * uWhiteBalance * uChannelScale;
  return clamp(uCalibration * balanced * uCalibrationExposure, vec3(-16.0), vec3(16.0));
}

vec3 basicTone(vec3 color) {
  color *= exp2(clamp(uExposure, -10.0, 10.0));
  float sourceLuminance = luminance(color);
  float shadowMask = boundedSmoothstep(0.7, 0.0, sourceLuminance);
  float highlightMask = boundedSmoothstep(0.35, 1.0, sourceLuminance);
  float sharedAdjustment = shadowMask * uShadows * 0.0015 +
    highlightMask * uHighlights * 0.0012 +
    boundedSmoothstep(0.72, 1.0, sourceLuminance) * uWhites * 0.0012 +
    boundedSmoothstep(0.25, 0.0, sourceLuminance) * uBlacks * 0.0012;
  float contrast = 1.0 + clamp(uContrast, -100.0, 100.0) * 0.0035;
  color = (color + sharedAdjustment - 0.5) * contrast + 0.5;
  if (uSaturation != 0.0) {
    float gray = luminance(color);
    color = vec3(gray) + (color - gray) * max(0.0, 1.0 + uSaturation / 100.0);
  }
  if (uVibrance != 0.0) {
    float gray = luminance(color);
    float saturation = max(max(color.r, color.g), color.b) - min(min(color.r, color.g), color.b);
    float scale = max(0.0, 1.0 + uVibrance / 100.0 * (1.0 - clamp(saturation, 0.0, 1.0)));
    color = vec3(gray) + (color - gray) * scale;
  }
  return clamp(color, vec3(-16.0), vec3(16.0));
}

vec4 curveSample(float value) {
  float position = clamp(value, 0.0, 1.0) * 1023.0;
  int low = int(floor(position));
  int high = min(low + 1, 1023);
  return mix(
    texelFetch(uCurves, ivec2(low, 0), 0),
    texelFetch(uCurves, ivec2(high, 0), 0),
    position - float(low)
  );
}

vec3 curves(vec3 color) {
  if (uCurvesIdentity > 0.5) return color;
  vec3 master = vec3(
    curveSample(color.r).r,
    curveSample(color.g).r,
    curveSample(color.b).r
  );
  return vec3(
    curveSample(master.r).g,
    curveSample(master.g).b,
    curveSample(master.b).a
  );
}

float wrapHue(float value) {
  return mod(mod(value, 360.0) + 360.0, 360.0);
}

float circularHueDistance(float left, float right) {
  return abs(mod(wrapHue(left) - wrapHue(right) + 540.0, 360.0) - 180.0);
}

vec3 rgbToHsl(vec3 color) {
  vec3 bounded = clamp(color, vec3(0.0), vec3(1.0));
  float maximum = max(max(bounded.r, bounded.g), bounded.b);
  float minimum = min(min(bounded.r, bounded.g), bounded.b);
  float luminance = (maximum + minimum) * 0.5;
  float delta = maximum - minimum;
  if (delta == 0.0) return vec3(0.0, 0.0, luminance);
  float saturation = delta / (1.0 - abs(2.0 * luminance - 1.0));
  float hue;
  if (maximum == bounded.r) hue = 60.0 * mod((bounded.g - bounded.b) / delta, 6.0);
  else if (maximum == bounded.g) hue = 60.0 * ((bounded.b - bounded.r) / delta + 2.0);
  else hue = 60.0 * ((bounded.r - bounded.g) / delta + 4.0);
  return vec3(wrapHue(hue), saturation, luminance);
}

vec3 hslToRgb(vec3 color) {
  float hue = wrapHue(color.x);
  float saturation = clamp(color.y, 0.0, 1.0);
  float luminance = clamp(color.z, 0.0, 1.0);
  float chroma = (1.0 - abs(2.0 * luminance - 1.0)) * saturation;
  float segment = hue / 60.0;
  float secondary = chroma * (1.0 - abs(mod(segment, 2.0) - 1.0));
  vec3 primary = vec3(0.0);
  if (segment < 1.0) primary = vec3(chroma, secondary, 0.0);
  else if (segment < 2.0) primary = vec3(secondary, chroma, 0.0);
  else if (segment < 3.0) primary = vec3(0.0, chroma, secondary);
  else if (segment < 4.0) primary = vec3(0.0, secondary, chroma);
  else if (segment < 5.0) primary = vec3(secondary, 0.0, chroma);
  else primary = vec3(chroma, 0.0, secondary);
  float offset = luminance - chroma * 0.5;
  return primary + vec3(offset);
}

float rangeWeight(float distance, float falloff) {
  float boundedDistance = clamp(distance, 0.0, 1.0);
  if (boundedDistance >= 1.0) return 0.0;
  float feather = clamp(falloff, 0.0, 1.0);
  float inner = 1.0 - feather;
  if (feather == 0.0 || boundedDistance <= inner) return 1.0;
  float position = (boundedDistance - inner) / feather;
  float smoothAmount = position * position * (3.0 - 2.0 * position);
  return 1.0 - smoothAmount;
}

vec3 applyPointColor(vec3 color) {
  if (uPointColorCount == 0) return color;
  vec3 hsl = rgbToHsl(color);
  bool changed = false;
  for (int index = 0; index < 8; index++) {
    if (index >= uPointColorCount) break;
    if (uPointColorEnabled[index] < 0.5) continue;
    float hueShift = clamp(uPointColorHueShift[index], -180.0, 180.0);
    float saturationShift = clamp(uPointColorSaturationShift[index], -1.0, 1.0);
    float luminanceShift = clamp(uPointColorLuminanceShift[index], -1.0, 1.0);
    if (hueShift == 0.0 && saturationShift == 0.0 && luminanceShift == 0.0) continue;
    float hueDistance = circularHueDistance(hsl.x, uPointColorHue[index]) /
      clamp(uPointColorHueRange[index], 1.0, 180.0);
    float saturationDistance = abs(hsl.y - clamp(uPointColorSaturation[index], 0.0, 1.0)) /
      clamp(uPointColorSaturationRange[index], 0.01, 1.0);
    float luminanceDistance = abs(hsl.z - clamp(uPointColorLuminance[index], 0.0, 1.0)) /
      clamp(uPointColorLuminanceRange[index], 0.01, 1.0);
    float weight = rangeWeight(hueDistance, uPointColorFalloff[index]) *
      rangeWeight(saturationDistance, uPointColorFalloff[index]) *
      rangeWeight(luminanceDistance, uPointColorFalloff[index]);
    if (weight == 0.0) continue;
    changed = true;
    hsl = vec3(
      wrapHue(hsl.x + hueShift * weight),
      clamp(hsl.y + saturationShift * weight, 0.0, 1.0),
      clamp(hsl.z + luminanceShift * weight, 0.0, 1.0)
    );
  }
  return changed ? hslToRgb(hsl) : color;
}

vec3 applyMixer(vec3 color) {
  if (uMixerEnabled < 0.5) return color;
  vec3 hsl = rgbToHsl(color);
  float hueShift = 0.0;
  float saturationScale = 1.0;
  float luminanceShift = 0.0;
  const float centers[8] = float[8](0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0);
  for (int index = 0; index < 8; index++) {
    float distance = circularHueDistance(hsl.x, centers[index]);
    float weight = boundedSmoothstep(64.8, 0.0, distance);
    hueShift += uMixerHue[index] * weight;
    saturationScale += uMixerSaturation[index] * weight / 100.0;
    luminanceShift += uMixerLuminance[index] * weight * 0.005;
  }
  return hslToRgb(vec3(
    hsl.x + hueShift,
    hsl.y * saturationScale,
    hsl.z + luminanceShift
  ));
}

vec3 applyMonochrome(vec3 color) {
  if (uMonochromeEnabled < 0.5) return color;
  vec3 bounded = clamp(color, vec3(0.0), vec3(1.0));
  const float hues[8] = float[8](0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 275.0, 315.0);
  vec3 hsl = rgbToHsl(bounded);
  float weighted = 0.0;
  float totalWeight = 0.0;
  for (int index = 0; index < 8; index++) {
    float weight = max(0.0, 1.0 - circularHueDistance(hsl.x, hues[index]) / 60.0);
    weighted += weight * clamp(uMonochromeMixer[index], -100.0, 100.0);
    totalWeight += weight;
  }
  float base = dot(bounded, vec3(0.2126, 0.7152, 0.0722));
  float adjustment = totalWeight > 0.0 ? weighted / totalWeight / 100.0 : 0.0;
  float luminance = clamp(base + adjustment * hsl.y * 0.5, 0.0, 1.0);
  return vec3(luminance);
}

float gradingSmoothstep(float minimum, float maximum, float value) {
  return boundedSmoothstep(minimum, maximum, value);
}

vec3 gradingTint(float hue) {
  return hslToRgb(vec3(hue, 1.0, 0.5));
}

vec3 applyGradingWheel(
  vec3 color,
  float hue,
  float saturationValue,
  float luminanceValue,
  float weight
) {
  float saturation = clamp(saturationValue, 0.0, 100.0);
  float luminance = clamp(luminanceValue, -100.0, 100.0);
  if (weight == 0.0 || (saturation == 0.0 && luminance == 0.0)) return color;
  vec3 tint = gradingTint(hue);
  vec3 result = color + (tint - vec3(0.5)) * (saturation / 100.0) * weight +
    vec3(luminance / 100.0 * 0.25 * weight);
  return clamp(result, vec3(0.0), vec3(1.0));
}

vec3 applyGrading(vec3 color) {
  float value = clamp(luminance(color), 0.0, 1.0);
  float balanceShift = clamp(uGradingBalance, -100.0, 100.0) / 500.0;
  float feather = 0.05 + clamp(uGradingBlending, 0.0, 100.0) / 400.0;
  float shadowPivot = clamp(0.35 + balanceShift, 0.1, 0.7);
  float highlightPivot = clamp(0.65 + balanceShift, 0.3, 0.9);
  float shadows = 1.0 - gradingSmoothstep(shadowPivot - feather, shadowPivot + feather, value);
  float highlights = gradingSmoothstep(highlightPivot - feather, highlightPivot + feather, value);
  float midtones = max(0.0, 1.0 - shadows - highlights);
  float total = shadows + midtones + highlights;
  if (total > 1.0) {
    shadows /= total;
    midtones /= total;
    highlights /= total;
  }
  vec3 result = applyGradingWheel(
    color,
    uGradingShadowsHue,
    uGradingShadowsSaturation,
    uGradingShadowsLuminance,
    shadows
  );
  result = applyGradingWheel(
    result,
    uGradingMidtonesHue,
    uGradingMidtonesSaturation,
    uGradingMidtonesLuminance,
    midtones
  );
  return applyGradingWheel(
    result,
    uGradingHighlightsHue,
    uGradingHighlightsSaturation,
    uGradingHighlightsLuminance,
    highlights
  );
}

vec3 denoise(vec2 uv) {
  vec3 center = sourceColor(uv);
  if (uDenoiseLuminance == 0.0 && uDenoiseColor == 0.0) return center;
  float radius = 1.0 + uDenoiseLuminance * 2.0;
  vec2 diagonal = vec2(radius * 0.70710678118) / uSourceSize;
  vec2 horizontal = vec2(radius / uSourceSize.x, 0.0);
  vec2 vertical = vec2(0.0, radius / uSourceSize.y);
  vec3 average = (
    sourceColor(uv) +
    sourceColor(uv + horizontal) + sourceColor(uv - horizontal) +
    sourceColor(uv + vertical) + sourceColor(uv - vertical) +
    sourceColor(uv + diagonal) + sourceColor(uv + vec2(-diagonal.x, diagonal.y)) +
    sourceColor(uv + vec2(diagonal.x, -diagonal.y)) + sourceColor(uv - diagonal)
  ) / 9.0;
  float centerLuminance = luminance(center);
  float averageLuminance = luminance(average);
  float edge = abs(centerLuminance - averageLuminance);
  float contrastThreshold = 0.005 + uDenoiseContrast / 500.0;
  float edgeProtection = clamp(edge / contrastThreshold, 0.0, 1.0);
  float luminanceMix = uDenoiseLuminance * (1.0 - edgeProtection * uDenoiseDetail);
  float targetLuminance = centerLuminance +
    (averageLuminance - centerLuminance) * luminanceMix;
  float luminanceDelta = targetLuminance - centerLuminance;
  float colorMix = uDenoiseColor * (0.5 + uDenoiseColorSmoothness * 0.5) *
    (1.0 - edgeProtection * uDenoiseColorDetail);
  vec3 centerChroma = center - vec3(centerLuminance);
  vec3 averageChroma = average - vec3(averageLuminance);
  return clamp(vec3(centerLuminance + luminanceDelta) +
    centerChroma + (averageChroma - centerChroma) * colorMix,
    vec3(0.0), vec3(16.0));
}

vec4 localLayer(int layer) {
  ivec2 pixel = ivec2(gl_FragCoord.xy);
  if (uMaskCount > 0) {
    vec4 value = vec4(0.0);
    for (int mask = 0; mask < 8; ++mask) {
      if (mask >= uMaskCount) break;
      float coverage = texelFetch(uMaskCoverage, ivec3(pixel.x, uOutputSize.y - 1 - pixel.y, mask), 0).r;
      vec4 adjustment = uMaskValues[mask * 5 + layer];
      if (layer == 4) {
        float weight = adjustment.a * coverage;
        value += vec4(adjustment.rgb * weight, weight);
      } else {
        value += adjustment * coverage;
      }
    }
    if (layer == 4) return vec4(value.a > 0.0 ? value.rgb / value.a : vec3(1.0), clamp(value.a, 0.0, 100.0));
    if (layer == 0) return clamp(value, vec4(-5.0, -100.0, -100.0, -100.0), vec4(5.0, 100.0, 100.0, 100.0));
    return clamp(value, vec4(layer == 3 ? 0.0 : -100.0), vec4(100.0));
  }
  return texelFetch(
    uLocalAdjustments,
    ivec2(pixel.x * 5 + layer, uOutputSize.y - 1 - pixel.y),
    0
  );
}

vec3 applyLocalBasic(vec3 color, vec4 first, vec4 second, vec4 third) {
  float gain = exp2(clamp(first.r, -10.0, 10.0));
  color *= gain;
  color *= vec3(
    1.0 + second.b * 0.00008 + second.a * 0.00002,
    1.0 - abs(second.a) * 0.00003,
    1.0 - second.b * 0.00008 - second.a * 0.00002
  );
  float sourceLuminance = luminance(color);
  float sharedAdjustment = boundedSmoothstep(0.7, 0.0, sourceLuminance) * first.a * 0.0015 +
    boundedSmoothstep(0.35, 1.0, sourceLuminance) * first.b * 0.0012 +
    boundedSmoothstep(0.72, 1.0, sourceLuminance) * second.r * 0.0012 +
    boundedSmoothstep(0.25, 0.0, sourceLuminance) * second.g * 0.0012;
  float contrast = 1.0 + clamp(first.g, -100.0, 100.0) * 0.0035;
  color = (color + sharedAdjustment - 0.5) * contrast + 0.5;
  if (third.g != 0.0) {
    float gray = luminance(color);
    color = vec3(gray) + (color - gray) * max(0.0, 1.0 + third.g / 100.0);
  }
  if (third.r != 0.0) {
    float gray = luminance(color);
    float saturation = max(max(color.r, color.g), color.b) - min(min(color.r, color.g), color.b);
    float scale = max(0.0, 1.0 + third.r / 100.0 * (1.0 - clamp(saturation, 0.0, 1.0)));
    color = vec3(gray) + (color - gray) * scale;
  }
  return clamp(color, vec3(-16.0), vec3(16.0));
}

vec3 applyLocalEffects(vec3 color, vec4 presence, vec4 effects, vec4 colorize) {
  float sourceLuminance = luminance(color);
  float presenceAmount = (presence.b * 0.0015 + presence.a * 0.002) * (sourceLuminance - 0.5);
  color += vec3(presenceAmount);
  float detail = effects.r * 0.001 * (sourceLuminance - 0.5);
  color += vec3(detail);
  float smoothing = clamp((effects.g + effects.b) / 250.0, 0.0, 0.8);
  color += (vec3(sourceLuminance) - color) * smoothing;
  if (effects.a > 0.0) {
    float neutral = (color.r + color.b) * 0.5;
    float amount = effects.a / 100.0;
    color.r += (neutral - color.r) * amount;
    color.b += (neutral - color.b) * amount;
  }
  float colorizeAmount = colorize.a / 100.0;
  if (colorizeAmount > 0.0) {
    color += (colorize.rgb - color) * colorizeAmount;
  }
  return clamp(color, vec3(-16.0), vec3(16.0));
}

vec3 applyLocalAdjustments(vec3 color) {
  if (uLocalEnabled < 0.5) return color;
  vec4 basicFirst = localLayer(0);
  vec4 basicSecond = localLayer(1);
  vec4 basicThird = localLayer(2);
  vec4 presence = basicThird;
  vec4 effects = localLayer(3);
  vec4 colorize = localLayer(4);
  return applyLocalEffects(
    applyLocalBasic(color, basicFirst, basicSecond, basicThird),
    presence,
    effects,
    colorize
  );
}

vec2 invertQuarterTurns(vec2 point, int turns) {
  if (turns == 1) return vec2(point.y, 1.0 - point.x);
  if (turns == 2) return vec2(1.0 - point.x, 1.0 - point.y);
  if (turns == 3) return vec2(1.0 - point.y, point.x);
  return point;
}

vec2 exifOrientedToStored(vec2 point, int orientation) {
  if (orientation == 2) return vec2(1.0 - point.x, point.y);
  if (orientation == 3) return vec2(1.0 - point.x, 1.0 - point.y);
  if (orientation == 4) return vec2(point.x, 1.0 - point.y);
  if (orientation == 5) return vec2(point.y, point.x);
  if (orientation == 6) return vec2(point.y, 1.0 - point.x);
  if (orientation == 7) return vec2(1.0 - point.y, 1.0 - point.x);
  if (orientation == 8) return vec2(1.0 - point.y, point.x);
  return point;
}

vec4 resolveMapping() {
  vec2 base = (gl_FragCoord.xy + uRegionOrigin) / uFullOutputSize;
  if (uIdentityGeometry) return vec4(base, 0.0, 1.0);
  if (!uGeometryValid) return vec4(0.0);
  vec2 outputPoint = uLoupeZoom == 1.0
    ? base
    : uLoupeCenter + (base - vec2(0.5)) / uLoupeZoom;
  vec2 point = uUserCrop.xy + outputPoint * uUserCrop.zw;
  vec3 h1 = uUprightInverse * vec3(point, 1.0);
  if (abs(h1.z) < 1e-10) return vec4(0.0);
  point = h1.xy / h1.z;
  vec3 h2 = uManualInverse * vec3(point, 1.0);
  if (abs(h2.z) < 1e-10) return vec4(0.0);
  point = h2.xy / h2.z;
  if (uUserSin != 0.0 || uUserCos != 1.0) {
    float rx = (point.x - 0.5) * uUserAspect;
    float ry = point.y - 0.5;
    point = vec2(
      0.5 + (rx * uUserCos - ry * uUserSin) / uUserAspect,
      0.5 + rx * uUserSin + ry * uUserCos
    );
  }
  if (uUserFlipX) point.x = 1.0 - point.x;
  if (uUserFlipY) point.y = 1.0 - point.y;
  point = invertQuarterTurns(point, uUserQuarterTurns);
  if (point.x < 0.0 || point.x > 1.0 || point.y < 0.0 || point.y > 1.0) {
    return vec4(0.0);
  }
  point = clamp(point, vec2(0.0), vec2(1.0));
  if (uOpticsK1 != 0.0) {
    vec2 d = point - vec2(0.5);
    float r2 = dot(d, d);
    float radial = clamp(1.0 + uOpticsK1 * r2, 0.125, 8.0);
    point = vec2(0.5) + d * radial;
  }
  point = exifOrientedToStored(point, uExifOrientation);
  if (point.x < 0.0 || point.x > 1.0 || point.y < 0.0 || point.y > 1.0) {
    return vec4(0.0);
  }
  return vec4(point, 0.0, 1.0);
}

void main() {
  vec4 mapping = resolveMapping();
#ifdef NATIVE_SOURCE_PYRAMID
  vec2 dx = dFdx(mapping.xy) * uSourceSize;
  vec2 dy = dFdy(mapping.xy) * uSourceSize;
  vec2 validityGradient = vec2(dFdx(mapping.a), dFdy(mapping.a));
  float trace = dot(dx, dx) + dot(dy, dy);
  float determinant = dx.x * dy.y - dx.y * dy.x;
  float largest = 0.5 * (trace + sqrt(max(0.0, trace * trace - 4.0 * determinant * determinant)));
  float footprint = sqrt(determinant * determinant / max(largest, 0.000001));
  if (any(notEqual(validityGradient, vec2(0.0))) || isnan(footprint) || isinf(footprint)) {
    footprint = uSourceReduction;
  }
  if (uSourceReductionEnabled) {
    for (int level = 0; level < 16; ++level) {
      if (level >= uSourcePyramidLevels) break;
      vec2 reduction = uSourceSize / vec2(textureSize(uSourcePyramid, level));
      if (max(reduction.x, reduction.y) > footprint * 1.000001) break;
      sourcePyramidLevel = level;
    }
  }
#endif
  if (mapping.a < 0.5) {
    outColor = vec4(0.0);
    outToneInput = vec4(0.0);
    outPointColorInput = vec4(0.0);
    return;
  }
  vec3 toneInput = denoise(mapping.xy);
  vec3 pointColorInput = curves(basicTone(toneInput));
  vec3 color = applyPointColor(pointColorInput);
  color = applyMixer(color);
  color = applyMonochrome(color);
  color = applyGrading(color);
  color = applyLocalAdjustments(color);
  outColor = vec4(color, 1.0);
  outToneInput = vec4(toneInput, 1.0);
  outPointColorInput = vec4(pointColorInput, 1.0);
}
"#;

const SPATIAL_GLSL: &str = r#"#version 300 es
precision highp float;
uniform sampler2D uImage;
uniform vec2 uImageSize;
uniform int uMode;
uniform float uAmount;
uniform float uRadius;
uniform float uDetail;
uniform float uMasking;
in vec2 vUv;
out vec4 outColor;

float luminance(vec3 color) {
  return dot(color, vec3(0.2126, 0.7152, 0.0722));
}

vec3 texelAt(ivec2 pixel) {
  return texelFetch(uImage, pixel, 0).rgb;
}

vec3 sampleAt(vec2 offsetPixels) {
  ivec2 coordinate = ivec2(gl_FragCoord.xy) + ivec2(floor(offsetPixels));
  ivec2 low = clamp(coordinate, ivec2(0), ivec2(uImageSize) - 1);
  ivec2 high = clamp(coordinate + ivec2(1), ivec2(0), ivec2(uImageSize) - 1);
  vec2 fraction = fract(offsetPixels);
  vec3 top = mix(
    texelAt(ivec2(low.x, low.y)),
    texelAt(ivec2(high.x, low.y)),
    fraction.x
  );
  vec3 bottom = mix(
    texelAt(ivec2(low.x, high.y)),
    texelAt(ivec2(high.x, high.y)),
    fraction.x
  );
  return mix(top, bottom, fraction.y);
}

vec3 nineTap(float radius) {
  float diagonal = radius * 0.70710678118;
  return (
    sampleAt(vec2(0.0)) + sampleAt(vec2(radius, 0.0)) +
    sampleAt(vec2(-radius, 0.0)) + sampleAt(vec2(0.0, radius)) +
    sampleAt(vec2(0.0, -radius)) + sampleAt(vec2(diagonal, diagonal)) +
    sampleAt(vec2(-diagonal, diagonal)) + sampleAt(vec2(diagonal, -diagonal)) +
    sampleAt(vec2(-diagonal, -diagonal))
  ) / 9.0;
}

void main() {
  vec2 pixelCenter = gl_FragCoord.xy - vec2(0.5);
  vec4 source = texelFetch(uImage, ivec2(pixelCenter), 0);
  if (source.a == 0.0) {
    outColor = source;
    return;
  }
  vec3 center = source.rgb;
  vec3 average = nineTap(uRadius);
  vec3 result = center;
  if (uMode == 0) {
    result = center + (center - average) * uAmount * 4.8;
  } else if (uMode == 1) {
    float adjustment = (luminance(center) - luminance(average)) * uAmount * (uAmount < 0.0 ? 1.6 : 3.2);
    result = center + adjustment;
  } else if (uMode == 2) {
    if (uAmount > 0.0) {
      float darkChannel = clamp(min(min(average.r, average.g), average.b), 0.0, 1.0);
      float transmission = clamp(1.0 - uAmount * darkChannel * 0.8, 0.2, 1.0);
      result = (center - (1.0 - transmission)) / transmission;
    } else {
      float haze = -uAmount * 0.4;
      result = center * (1.0 - haze) + haze;
    }
  } else {
    float edge = abs(luminance(center) - luminance(average));
    float threshold = uMasking * 0.08;
    float edgeWeight = threshold == 0.0 ? 1.0 : clamp((edge - threshold) / 0.04, 0.0, 1.0);
    result = center + (center - average) * uAmount * uDetail * edgeWeight;
  }
  outColor = vec4(clamp(result, vec3(0.0), vec3(16.0)), source.a);
}
"#;

const POST_CROP_GLSL: &str = r#"#version 300 es
precision highp float;
precision highp int;
uniform sampler2D uImage;
uniform vec2 uImageSize;
uniform vec2 uImageOrigin;
uniform float uVignette;
uniform float uMidpoint;
uniform float uRoundness;
uniform float uFeather;
uniform float uHighlights;
uniform float uGrain;
uniform float uGrainRoughness;
uniform highp usampler2D uGrainCoordinates;
uniform int uRegionHeight;
in vec2 vUv;
out vec4 outColor;

float luminance(vec3 color) {
  return dot(color, vec3(0.2126, 0.7152, 0.0722));
}

float noise01(uvec2 pixel) {
  uint value = (pixel.x + 1u) * 0x1f123bb5u ^ (pixel.y + 1u) * 0x5f356495u;
  value ^= value >> 16u;
  value *= 0x45d9f3bu;
  value ^= value >> 16u;
  return float(value) / 4294967295.0;
}

void main() {
  vec4 source = texelFetch(uImage, ivec2(gl_FragCoord.xy), 0);
  vec3 color = source.rgb;
  if (source.a > 0.0 && uVignette != 0.0) {
    vec2 normalized = abs(((gl_FragCoord.xy + uImageOrigin) / uImageSize - 0.5) * 2.0);
    float boxDistance = max(normalized.x, normalized.y);
    float roundDistance = length(normalized) * 0.70710678118;
    float shapeMix = uRoundness * 0.005 + 0.5;
    float shape = mix(boxDistance, roundDistance, shapeMix);
    float midpoint = 0.15 + 0.65 * uMidpoint / 100.0;
    float feather = max(0.01, 0.03 + 0.72 * uFeather / 100.0);
    float edge = smoothstep(midpoint, midpoint + feather, shape);
    float protection = smoothstep(0.45, 1.0, luminance(color)) * uHighlights / 100.0;
    float mask = edge * (1.0 - protection);
    float darken = 1.0 - mask * max(0.0, -uVignette) * 0.008;
    float lighten = mask * max(0.0, uVignette) * 0.006;
    color = color * darken + lighten;
  }
  if (source.a > 0.0 && uGrain != 0.0) {
    uvec4 x = texelFetch(uGrainCoordinates, ivec2(int(gl_FragCoord.x), 0), 0);
    uvec4 y = texelFetch(uGrainCoordinates, ivec2(uRegionHeight - 1 - int(gl_FragCoord.y), 0), 0);
    float fine = noise01(uvec2(x.r, y.b));
    float coarse = noise01(uvec2(x.g, y.a));
    color += (mix(fine, coarse, uGrainRoughness / 100.0) - 0.5) * uGrain * 0.004;
  }
  outColor = vec4(color, source.a);
}
"#;

const ENCODE_GLSL: &str = r#"#version 300 es
precision highp float;
uniform sampler2D uImage;
in vec2 vUv;
out vec4 outColor;

float encodeSrgb(float value) {
  float bounded = clamp(value, 0.0, 1.0);
  return bounded <= 0.0031308
    ? bounded * 12.92
    : 1.055 * pow(bounded, 1.0 / 2.4) - 0.055;
}

void main() {
  vec4 source = texelFetch(uImage, ivec2(gl_FragCoord.xy), 0);
  outColor = vec4(
    encodeSrgb(source.r),
    encodeSrgb(source.g),
    encodeSrgb(source.b),
    source.a
  );
}
"#;
