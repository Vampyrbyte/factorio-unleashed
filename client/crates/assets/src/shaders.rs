//! The game's own shaders, read from the user's install (`data/core/graphics/shaders`) and converted
//! at launch for wgpu. Nothing of the game's is part of this project: the conversion below is
//! generic, applies to any OpenGL 3.3-style GLSL, and its output only ever lands in the local cache.
//!
//! What the conversion does, all mechanical:
//! - `#version` becomes 450 (Vulkan-style GLSL, which naga reads);
//! - uniform blocks, textures and samplers get `set = 0` and binding numbers in declaration order;
//! - stage inputs and outputs without a location get one (vertex outputs and fragment inputs are
//!   matched by name when the two stages are converted as a pair);
//! - combined samplers (`sampler2D` and kin) are split into a texture and a sampler, as wgpu needs:
//!   in declarations, function parameters, arguments, and the built-in texture functions;
//! - texel buffers (`samplerBuffer` and kin), which wgpu doesn't have, become read-only storage
//!   buffers of 4-component texels, and `texelFetch` on them an index. Storage buffers can't be
//!   passed to functions, so texel-buffer parameters and arguments are dropped, which leaves the
//!   function reading the global buffer, as long as parameter and global share the name;
//! - loose uniforms (outside any block) are gathered into one block;
//! - `gl_VertexID` and `gl_InstanceID` become `gl_VertexIndex` and `gl_InstanceIndex`.
//!
//! What each shader expects to be bound comes out as an [`Interface`], by the names the shader
//! uses, so callers bind by name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use naga::ShaderStage;

use serde::{Deserialize, Serialize};

use crate::install::{Fnv, Install, cache_dir};

/// Bumped whenever the conversion changes, so cached output is redone (it's part of the hash).
const CONVERTER_VERSION: u32 = 1;

/// Something a shader expects bound, by its name in the shader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingKind {
    /// A uniform block (`std140`). `members` are the block's member names in order.
    UniformBlock { block: String, members: Vec<String> },
    /// The texture half of a split combined sampler; `ty` is the original GLSL type (`sampler2D`...).
    Texture { ty: String },
    /// The sampler half of a split combined sampler.
    Sampler { comparison: bool },
    /// A texel buffer, now a storage buffer of `texel` (`vec4`, `ivec4` or `uvec4`) elements.
    TexelBuffer { texel: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The name in the original shader (a texture and its sampler share it).
    pub name: String,
    pub binding: u32,
    pub kind: BindingKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interface {
    pub bindings: Vec<Binding>,
    /// Stage inputs and outputs: (name, type, location).
    pub inputs: Vec<(String, String, u32)>,
    pub outputs: Vec<(String, String, u32)>,
}

pub struct Converted {
    pub source: String,
    pub interface: Interface,
}

/// What's kept beside a converted shader in the cache.
#[derive(Serialize, Deserialize)]
struct CacheEntry {
    hash: String,
    interface: Interface,
}

pub struct Compiled {
    pub module: naga::Module,
    pub info: naga::valid::ModuleInfo,
    pub interface: Interface,
}

// ---- Tokens ----

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Ident,
    Number,
    Punct,
    /// Whitespace and comments.
    Space,
    /// A whole preprocessor line.
    Directive,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    text: String,
}

fn tokenize(src: &str) -> Vec<Token> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line_start = true;
    while i < b.len() {
        let start = i;
        let c = b[i];
        let kind = if c == b'#' && line_start {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            Kind::Directive
        } else if c.is_ascii_whitespace() {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            Kind::Space
        } else if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            Kind::Space
        } else if b[i..].starts_with(b"/*") {
            i += 2;
            while i < b.len() && !b[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(b.len());
            Kind::Space
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            Kind::Ident
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                i += 1;
            }
            Kind::Number
        } else {
            i += 1;
            Kind::Punct
        };
        let text = &src[start..i];
        line_start = match kind {
            Kind::Space => text.contains('\n') || line_start,
            Kind::Directive => true,
            _ => false,
        };
        out.push(Token { kind, text: text.to_string() });
    }
    out
}

/// Combined sampler types: (texture type, comparison sampler).
fn split_sampler(ty: &str) -> Option<(String, bool)> {
    let (prefix, rest) = match ty.as_bytes().first() {
        Some(b'i' | b'u') => (&ty[..1], &ty[1..]),
        _ => ("", ty),
    };
    let rest = rest.strip_prefix("sampler")?;
    if rest.is_empty() || rest.starts_with("Buffer") {
        return None;
    }
    let (dims, shadow) = match rest.strip_suffix("Shadow") {
        Some(d) => (d, true),
        None => (rest, false),
    };
    Some((format!("{prefix}texture{dims}"), shadow))
}

fn texel_buffer(ty: &str) -> Option<&'static str> {
    match ty {
        "samplerBuffer" => Some("vec4"),
        "isamplerBuffer" => Some("ivec4"),
        "usamplerBuffer" => Some("uvec4"),
        _ => None,
    }
}

const TEXTURE_FUNCTIONS: &[&str] = &[
    "texture",
    "textureLod",
    "textureOffset",
    "textureLodOffset",
    "textureGrad",
    "textureGradOffset",
    "textureProj",
    "textureProjLod",
    "textureProjOffset",
    "textureGather",
    "textureGatherOffset",
    "textureSize",
    "textureQueryLod",
    "textureQueryLevels",
    "texelFetch",
    "texelFetchOffset",
];

const INTERPOLATION: &[&str] = &["flat", "smooth", "noperspective", "centroid", "sample"];

/// Index of the next non-space token after `i`.
fn next(t: &[Token], i: usize) -> Option<usize> {
    (i + 1..t.len()).find(|&j| t[j].kind != Kind::Space)
}

/// Index of the previous non-space token before `i`.
fn prev(t: &[Token], i: usize) -> Option<usize> {
    (0..i).rev().find(|&j| t[j].kind != Kind::Space)
}

/// The `)` matching the `(` at `open`.
fn matching_paren(t: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (j, tok) in t.iter().enumerate().skip(open) {
        match tok.text.as_str() {
            "(" => depth += 1,
            ")" => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
    }
    None
}

/// Drops tokens `a..=b` and the comma next to them (after, or else before).
fn drop_with_comma(t: &[Token], repl: &mut HashMap<usize, Option<String>>, a: usize, b: usize) {
    for j in a..=b {
        repl.insert(j, None);
    }
    if let Some(c) = next(t, b).filter(|&c| t[c].text == ",") {
        repl.insert(c, None);
    } else if let Some(c) = prev(t, a).filter(|&c| t[c].text == ",") {
        repl.insert(c, None);
    }
}

/// A global (brace depth 0) statement: token range, ending at `;` or `{` inclusive.
struct Statement {
    start: usize,
    end: usize,
}

fn statements(t: &[Token]) -> Vec<Statement> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    for (i, tok) in t.iter().enumerate() {
        if matches!(tok.kind, Kind::Space | Kind::Directive) {
            continue;
        }
        match tok.text.as_str() {
            "{" => {
                if depth == 0
                    && let Some(s) = start.take()
                {
                    out.push(Statement { start: s, end: i });
                }
                depth += 1;
            }
            "}" => depth -= 1,
            ";" if depth == 0 => {
                if let Some(s) = start.take() {
                    out.push(Statement { start: s, end: i });
                }
            }
            _ if depth == 0 && start.is_none() => start = Some(i),
            _ => {}
        }
    }
    out
}

/// Non-space token texts of `t[s..=e]`.
fn words(t: &[Token], s: usize, e: usize) -> Vec<(usize, &str)> {
    (s..=e).filter(|&i| t[i].kind != Kind::Space).map(|i| (i, t[i].text.as_str())).collect()
}

/// Converts one stage. For a fragment shader, `varyings` (the vertex stage's outputs, by name) fixes
/// its inputs' locations to match. Bindings are numbered from `first_binding`, so the two stages of
/// a pipeline don't collide.
pub fn convert(
    src: &str,
    stage: ShaderStage,
    varyings: Option<&[(String, String, u32)]>,
    first_binding: u32,
) -> Result<Converted> {
    let t = tokenize(src);
    let mut iface = Interface::default();
    // Replacement text per token index (None: drop it).
    let mut repl: HashMap<usize, Option<String>> = HashMap::new();
    let mut binding = first_binding;
    let mut next_binding = || {
        binding += 1;
        binding - 1
    };

    // Every name declared with a combined-sampler or texel-buffer type, globals and parameters.
    let mut samplers: HashMap<String, String> = HashMap::new();
    for (i, tok) in t.iter().enumerate() {
        if tok.kind == Kind::Ident
            && (split_sampler(&tok.text).is_some() || texel_buffer(&tok.text).is_some())
            && let Some(n) = next(&t, i)
            && t[n].kind == Kind::Ident
        {
            samplers.insert(t[n].text.clone(), tok.text.clone());
        }
    }

    // Loose uniforms, gathered into one block at the first one.
    let mut loose: Vec<(String, String)> = Vec::new();
    let mut loose_at = None;

    // Global texel buffers, by name.
    let mut globals: Vec<(String, String)> = Vec::new();
    let mut in_location = 0u32;
    let mut out_location = 0u32;
    for st in statements(&t) {
        let w = words(&t, st.start, st.end);
        let texts: Vec<&str> = w.iter().map(|(_, s)| *s).collect();
        // Skip a leading layout(...) when classifying.
        let (layout, body) = if texts.first() == Some(&"layout") {
            let open = w.get(1).map(|x| x.0).context("layout without (")?;
            let close = matching_paren(&t, open).context("unclosed layout")?;
            let k = w.iter().position(|x| x.0 > close).unwrap_or(w.len());
            (Some((open, close)), k)
        } else {
            (None, 0)
        };
        let rest = &texts[body..];
        let layout_has =
            |what: &str| layout.is_some_and(|(o, c)| (o..=c).any(|i| t[i].kind == Kind::Ident && t[i].text == what));
        let quals: Vec<&str> = rest.iter().copied().take_while(|s| INTERPOLATION.contains(s)).collect();
        let rest = &rest[quals.len()..];
        match rest.first().copied() {
            Some("uniform" | "buffer") if texts.last() == Some(&"{") => {
                // A block: `uniform Name {` (members follow up to the matching `}`).
                let std = if rest[0] == "uniform" { "std140" } else { "std430" };
                let b = next_binding();
                match layout {
                    Some((_, close)) => {
                        repl.insert(close, Some(format!(", set = 0, binding = {b})")));
                    }
                    None => {
                        let first = w[0].0;
                        repl.insert(first, Some(format!("layout({std}, set = 0, binding = {b}) {}", t[first].text)));
                    }
                }
                let block = rest.get(1).copied().unwrap_or_default().to_string();
                // Members: the identifier before each `;` (or `[`) inside the block.
                let mut members = Vec::new();
                let mut depth = 0;
                let mut last_ident = None;
                for tok in &t[st.end..] {
                    match tok.text.as_str() {
                        "{" => depth += 1,
                        "}" => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        ";" | "[" if depth == 1 => {
                            if let Some(n) = last_ident.take() {
                                members.push(n);
                            }
                        }
                        _ if tok.kind == Kind::Ident => last_ident = Some(tok.text.clone()),
                        _ => {}
                    }
                }
                // The instance name after the block, if any, is what the shader uses.
                iface.bindings.push(Binding {
                    name: block.clone(),
                    binding: b,
                    kind: BindingKind::UniformBlock { block, members },
                });
            }
            Some("uniform") => {
                let ty = rest.get(1).copied().context("uniform without a type")?;
                let name = rest.get(2).copied().context("uniform without a name")?.to_string();
                let tokens = (st.start..=st.end).collect::<Vec<_>>();
                let drop_all = |repl: &mut HashMap<usize, Option<String>>| {
                    for i in &tokens {
                        repl.insert(*i, None);
                    }
                };
                if let Some((tex, shadow)) = split_sampler(ty) {
                    drop_all(&mut repl);
                    let (bt, bs) = (next_binding(), next_binding());
                    let sampler = if shadow { "samplerShadow" } else { "sampler" };
                    repl.insert(
                        st.start,
                        Some(format!(
                            "layout(set = 0, binding = {bt}) uniform {tex} {name}_t;\n\
                             layout(set = 0, binding = {bs}) uniform {sampler} {name}_s;"
                        )),
                    );
                    iface.bindings.push(Binding {
                        name: name.clone(),
                        binding: bt,
                        kind: BindingKind::Texture { ty: ty.to_string() },
                    });
                    iface.bindings.push(Binding {
                        name,
                        binding: bs,
                        kind: BindingKind::Sampler { comparison: shadow },
                    });
                } else if let Some(texel) = texel_buffer(ty) {
                    drop_all(&mut repl);
                    let b = next_binding();
                    repl.insert(
                        st.start,
                        Some(format!(
                            "layout(std430, set = 0, binding = {b}) readonly buffer {name}_buffer {{ {texel} {name}_data[]; }};"
                        )),
                    );
                    globals.push((name.clone(), ty.to_string()));
                    iface.bindings.push(Binding {
                        name,
                        binding: b,
                        kind: BindingKind::TexelBuffer { texel: texel.into() },
                    });
                } else {
                    drop_all(&mut repl);
                    loose_at.get_or_insert(st.start);
                    let decl: String = rest[1..rest.len() - 1].join(" ");
                    loose.push((name, decl));
                }
            }
            Some(dir @ ("in" | "out")) if texts.last() == Some(&";") && rest.len() >= 3 => {
                let ty = rest[1].to_string();
                let name = rest[2].to_string();
                let input = dir == "in";
                let location = if layout_has("location") {
                    // Kept as written: read it back.
                    let (o, c) = layout.expect("has location");
                    let n = (o..=c).find(|&i| t[i].kind == Kind::Number).context("location without a number")?;
                    t[n].text.parse().context("bad location")?
                } else {
                    let loc = match (input, stage, varyings) {
                        (true, ShaderStage::Fragment, Some(v)) => match v.iter().find(|(n, _, _)| *n == name) {
                            Some((_, _, l)) => *l,
                            // Not from this vertex shader: a location past its outputs.
                            None => {
                                in_location = in_location.max(v.iter().map(|x| x.2 + 1).max().unwrap_or(0));
                                in_location += 1;
                                in_location - 1
                            }
                        },
                        (true, ..) => {
                            in_location += 1;
                            in_location - 1
                        }
                        (false, ..) => {
                            out_location += 1;
                            out_location - 1
                        }
                    };
                    match layout {
                        Some((_, close)) => {
                            repl.insert(close, Some(format!(", location = {loc})")));
                        }
                        None => {
                            let first = w[0].0;
                            repl.insert(first, Some(format!("layout(location = {loc}) {}", t[first].text)));
                        }
                    }
                    loc
                };
                if input {
                    iface.inputs.push((name, ty, location));
                } else {
                    iface.outputs.push((name, ty, location));
                }
            }
            Some("#version") => {}
            _ => {}
        }
    }
    if let Some(at) = loose_at {
        let b = next_binding();
        let members: String = loose.iter().map(|(_, d)| format!("    {d};\n")).collect();
        repl.insert(
            at,
            Some(format!("layout(std140, set = 0, binding = {b}) uniform LooseUniforms_ {{\n{members}}};")),
        );
        iface.bindings.push(Binding {
            name: "LooseUniforms_".into(),
            binding: b,
            kind: BindingKind::UniformBlock {
                block: "LooseUniforms_".into(),
                members: loose.iter().map(|(n, _)| n.clone()).collect(),
            },
        });
    }

    // Uses of split samplers and texel buffers, and renamed built-ins. Texel-buffer parameters named
    // differently from their global map to it here.
    let mut aliases: HashMap<String, String> = HashMap::new();
    for i in 0..t.len() {
        if repl.contains_key(&i) || t[i].kind != Kind::Ident {
            continue;
        }
        let text = t[i].text.as_str();
        match text {
            "gl_VertexID" => {
                repl.insert(i, Some("gl_VertexIndex".into()));
                continue;
            }
            "gl_InstanceID" => {
                repl.insert(i, Some("gl_InstanceIndex".into()));
                continue;
            }
            _ => {}
        }
        // A combined-sampler parameter: `sampler2D name` -> `texture2D name_t, sampler name_s`.
        if let Some((tex, shadow)) = split_sampler(text)
            && let Some(n) = next(&t, i)
            && t[n].kind == Kind::Ident
        {
            let name = &t[n].text;
            let sampler = if shadow { "samplerShadow" } else { "sampler" };
            repl.insert(i, Some(format!("{tex} {name}_t, {sampler} {name}_s")));
            repl.insert(n, None);
            continue;
        }
        // A texel-buffer parameter: dropped with its comma (see the module docs).
        if texel_buffer(text).is_some()
            && let Some(n) = next(&t, i)
            && t[n].kind == Kind::Ident
        {
            let param = &t[n].text;
            if !globals.iter().any(|(g, _)| g == param) {
                // Another name: the global it stands for, when only one fits.
                let fits: Vec<&String> = globals.iter().filter(|(_, ty)| ty == text).map(|(g, _)| g).collect();
                let [global] = fits.as_slice() else {
                    bail!("texel-buffer parameter {param}: no single global it can stand for");
                };
                aliases.insert(param.clone(), (*global).clone());
            }
            drop_with_comma(&t, &mut repl, i, n);
            continue;
        }
        let Some(ty) = samplers.get(text) else { continue };
        // Not a declaration (those were handled): a use.
        if prev(&t, i).is_some_and(|p| t[p].text == *ty) {
            continue;
        }
        let call = prev(&t, i)
            .filter(|&p| t[p].text == "(")
            .and_then(|p| prev(&t, p))
            .filter(|&f| TEXTURE_FUNCTIONS.contains(&t[f].text.as_str()));
        if texel_buffer(ty).is_some() {
            // texelFetch(buf, i) -> buf_data[int(i)]
            let Some(f) = call.filter(|&f| t[f].text == "texelFetch") else {
                // Passed on to a function, whose parameter is dropped too.
                drop_with_comma(&t, &mut repl, i, i);
                continue;
            };
            let open = next(&t, f).context("texelFetch without (")?;
            let close = matching_paren(&t, open).context("unclosed texelFetch")?;
            let comma = next(&t, i).filter(|&c| t[c].text == ",").context("texelFetch without an index")?;
            let buffer = aliases.get(text).map_or(text, String::as_str);
            repl.insert(f, Some(format!("{buffer}_data[int(")));
            for j in open..=comma {
                if j != f {
                    repl.insert(j, None);
                }
            }
            repl.insert(close, Some(")]".into()));
        } else if call.is_some() {
            repl.insert(i, Some(format!("{ty}({text}_t, {text}_s)")));
        } else {
            repl.insert(i, Some(format!("{text}_t, {text}_s")));
        }
    }

    let mut out = String::with_capacity(src.len() + 1024);
    for (i, tok) in t.iter().enumerate() {
        if tok.kind == Kind::Directive && tok.text.trim_start().starts_with("#version") {
            out.push_str("#version 450");
            continue;
        }
        match repl.get(&i) {
            Some(Some(r)) => out.push_str(r),
            Some(None) => {}
            None => out.push_str(&tok.text),
        }
    }
    Ok(Converted { source: out, interface: iface })
}

/// Parses and validates converted GLSL.
pub fn compile(c: Converted, stage: ShaderStage) -> Result<Compiled> {
    let mut frontend = naga::front::glsl::Frontend::default();
    let module = frontend.parse(&naga::front::glsl::Options::from(stage), &c.source).map_err(|e| {
        let first = e.errors.first().map(|e| format!("{:?}", e.kind)).unwrap_or_default();
        anyhow::anyhow!("parse: {first}")
    })?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| anyhow::anyhow!("validate: {:?}", e.into_inner()))?;
    Ok(Compiled { module, info, interface: c.interface })
}

/// The game's shaders, converted into the local cache. Each converted shader is kept with a hash of
/// what it was made from (the original file, the converter version and the conversion's inputs) and
/// its interface; when the hash no longer matches, it's converted again and replaced.
pub struct GameShaders {
    dir: PathBuf,
    cache: PathBuf,
}

impl GameShaders {
    pub fn new(install: &Install) -> Result<Self> {
        Ok(Self { dir: install.data_dir().join("core/graphics/shaders"), cache: cache_dir()?.join("shaders") })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// A vertex and fragment shader pair by file stem (e.g. `tiles-water-effect`); the fragment
    /// inputs follow the vertex outputs.
    pub fn pair(&self, vert: &str, frag: &str) -> Result<(Compiled, Compiled)> {
        let v = self.stage(vert, ShaderStage::Vertex, None, 0)?;
        let after = v.interface.bindings.iter().map(|b| b.binding + 1).max().unwrap_or(0);
        let f = self.stage(frag, ShaderStage::Fragment, Some(&v.interface.outputs), after)?;
        Ok((v, f))
    }

    /// One stage, converted (or read back from the cache) and compiled.
    pub fn stage(
        &self,
        stem: &str,
        stage: ShaderStage,
        varyings: Option<&[(String, String, u32)]>,
        first_binding: u32,
    ) -> Result<Compiled> {
        let ext = match stage {
            ShaderStage::Vertex => "vert",
            ShaderStage::Fragment => "frag",
            _ => bail!("only vertex and fragment shaders"),
        };
        let path = self.dir.join(format!("{stem}.{ext}"));
        let src = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let mut h = Fnv::new();
        h.write(src.as_bytes());
        h.write(&CONVERTER_VERSION.to_le_bytes());
        h.write(&first_binding.to_le_bytes());
        for (n, ty, l) in varyings.into_iter().flatten() {
            h.write(n.as_bytes());
            h.write(ty.as_bytes());
            h.write(&l.to_le_bytes());
        }
        let hash = format!("{:016x}", h.0);
        let cached = self.cache.join(format!("{stem}.{ext}"));
        let meta = self.cache.join(format!("{stem}.{ext}.json"));
        let hit = std::fs::read(&meta)
            .ok()
            .and_then(|m| serde_json::from_slice::<CacheEntry>(&m).ok())
            .filter(|m| m.hash == hash)
            .and_then(|m| Some(Converted { source: std::fs::read_to_string(&cached).ok()?, interface: m.interface }));
        let converted = match hit {
            Some(c) => c,
            None => {
                let c = convert(&src, stage, varyings, first_binding)
                    .with_context(|| format!("converting {stem}.{ext}"))?;
                let entry = CacheEntry { hash, interface: c.interface.clone() };
                let written = std::fs::create_dir_all(&self.cache)
                    .and_then(|_| std::fs::write(&cached, &c.source))
                    .and_then(|_| std::fs::write(&meta, serde_json::to_vec_pretty(&entry).unwrap_or_default()));
                if let Err(e) = written {
                    log::debug!("not cached: {}: {e}", cached.display());
                }
                c
            }
        };
        compile(converted, stage).with_context(|| format!("compiling {stem}.{ext}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A made-up shader in the shape these conversions handle (not taken from the game).
    const FRAG: &str = "#version 330
layout(std140) uniform Params
{
    vec4 tint;
    float speed;
} params;
uniform sampler2D colourTexture;
uniform usamplerBuffer table;
uniform float loose;
in vec2 uv;
flat in uint index;
layout(location = 0) out vec4 colour;
vec4 fetch(sampler2D t, vec2 at) { return texture(t, at); }
uvec4 look(usamplerBuffer lookup, int i) { return texelFetch(lookup, i); }
void main()
{
    uvec4 entry = texelFetch(table, int(index) * 2) + look(table, 1);
    colour = fetch(colourTexture, uv) * params.tint * loose + vec4(entry) + textureLod(colourTexture, uv, 0.0);
}
";

    const VERT: &str = "#version 330
in vec2 position;
out vec2 uv;
flat out uint index;
void main()
{
    uv = position;
    index = uint(gl_VertexID);
    gl_Position = vec4(position, 0.0, 1.0);
}
";

    #[test]
    fn converts_and_compiles_a_pair() {
        let v = compile(convert(VERT, ShaderStage::Vertex, None, 0).unwrap(), ShaderStage::Vertex).unwrap();
        assert_eq!(v.interface.inputs, [("position".into(), "vec2".into(), 0)]);
        let c = convert(FRAG, ShaderStage::Fragment, Some(&v.interface.outputs), 0).unwrap();
        let src = c.source.clone();
        let f = compile(c, ShaderStage::Fragment).unwrap_or_else(|e| panic!("{e:#}\n{src}"));
        let kinds: Vec<(&str, u32)> = f.interface.bindings.iter().map(|b| (b.name.as_str(), b.binding)).collect();
        assert_eq!(
            kinds,
            [("Params", 0), ("colourTexture", 1), ("colourTexture", 2), ("table", 3), ("LooseUniforms_", 4)]
        );
        assert_eq!(f.interface.inputs, [("uv".into(), "vec2".into(), 0), ("index".into(), "uint".into(), 1)]);
        assert_eq!(f.interface.outputs, [("colour".into(), "vec4".into(), 0)]);
        assert!(matches!(
            &f.interface.bindings[0].kind,
            BindingKind::UniformBlock { members, .. } if members == &["tint", "speed"]
        ));
    }
}
