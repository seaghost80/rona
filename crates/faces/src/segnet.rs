//! Small segmentation networks for the phone's AI masks (sky, subject): U²-Net-p shaped graphs
//! made of `Conv` (any dilation), `Relu`, `MaxPool` (ceil mode), `Resize` (bilinear to fixed
//! sizes), `Concat`, `Add` and `Sigmoid`, run on the CPU by this module's own kernels.
//!
//! [`crate::net`] stays the hardened interpreter for face models; this one shares only its ONNX
//! reader ([`crate::graph`]). The models it runs ship inside the app, but they are still checked:
//! an operator, attribute or shape it does not handle is an error when the model is loaded, never
//! a wrong answer later.

use std::collections::HashMap;

use ndarray::{ArrayView2, ArrayViewMut2, linalg::general_mat_mul};

use crate::graph::{self, Attr, Data, Graph, Node};

/// Largest working tensor (elements).
const MAX_TENSOR: usize = 64 * 1024 * 1024;
/// Output columns one convolution block lowers at a time.
const BLOCK: usize = 2048;
/// ImageNet normalization the models were trained with.
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

#[derive(Debug, thiserror::Error)]
pub enum SegError {
    #[error("the segmentation model is not usable: {0}")]
    Model(String),
    #[error("{0}")]
    Input(String),
}

type Result<T> = std::result::Result<T, SegError>;

fn model<T>(why: impl Into<String>) -> Result<T> {
    Err(SegError::Model(why.into()))
}

/// A `[1, C, H, W]` activation.
#[derive(Clone)]
struct Map {
    c: usize,
    h: usize,
    w: usize,
    data: Vec<f32>,
}

/// One step of the program, with its inputs and output as slots.
enum Step {
    Conv {
        x: usize,
        y: usize,
        w: usize,
        b: Option<usize>,
        co: usize,
        ci: usize,
        k: (usize, usize),
        s: (usize, usize),
        d: (usize, usize),
        p: [usize; 4],
    },
    Relu {
        x: usize,
        y: usize,
    },
    Sigmoid {
        x: usize,
        y: usize,
    },
    MaxPool {
        x: usize,
        y: usize,
        k: (usize, usize),
        s: (usize, usize),
    },
    Resize {
        x: usize,
        y: usize,
        h: usize,
        w: usize,
    },
    Concat {
        xs: Vec<usize>,
        y: usize,
    },
    Add {
        a: usize,
        b: usize,
        y: usize,
    },
}

/// A loaded network: weights by slot, and the steps in order.
pub struct SegNet {
    side: usize,
    steps: Vec<Step>,
    weights: Vec<Vec<f32>>,
    slots: usize,
    input: usize,
    output: usize,
    /// For each step, the activation slots it is the last user of (freed after it).
    frees: Vec<Vec<usize>>,
    threads: usize,
}

fn pair(n: &Node, name: &str, default: usize) -> Result<(usize, usize)> {
    match n.ints(name) {
        None => Ok((default, default)),
        Some([a, b]) if *a >= 0 && *b >= 0 => Ok((*a as usize, *b as usize)),
        Some(_) => model(format!("{} `{name}` must be two non-negative values", n.op)),
    }
}

fn floats<'a>(g: &'a Graph, name: &str) -> Result<&'a graph::Weight> {
    match g.weights.get(name) {
        Some(w) if matches!(w.data, Data::F32(_)) => Ok(w),
        _ => model(format!("`{name}` is not a float32 weight")),
    }
}

impl SegNet {
    /// Load a model: one `[1, 3, S, S]` input and the first graph output as the `[1, 1, S', S']` result.
    pub fn new(onnx: &[u8]) -> Result<SegNet> {
        let g = graph::load(onnx).map_err(|e| SegError::Model(e.to_string()))?;
        let (input_name, dims) = g.inputs.first().ok_or_else(|| SegError::Model("no input".into()))?;
        let side = match dims.as_slice() {
            [1, 3, h, w] if h == w && (32..=1024).contains(h) => *h,
            _ => return model("the input must be [1, 3, S, S] with S from 32 to 1024"),
        };
        let mut slot_of: HashMap<String, usize> = HashMap::new();
        let mut shapes: Vec<(usize, usize, usize)> = Vec::new();
        let mut weights: Vec<Vec<f32>> = Vec::new();
        let mut weight_slot: HashMap<String, usize> = HashMap::new();
        let new_slot = |name: &str, shape: (usize, usize, usize), slot_of: &mut HashMap<String, usize>, shapes: &mut Vec<_>| -> Result<usize> {
            if shape.0 * shape.1 * shape.2 > MAX_TENSOR || shape.0 * shape.1 * shape.2 == 0 {
                return model(format!("`{name}` has an unusable size"));
            }
            if slot_of.contains_key(name) {
                return model(format!("`{name}` is produced twice"));
            }
            shapes.push(shape);
            slot_of.insert(name.to_string(), shapes.len() - 1);
            Ok(shapes.len() - 1)
        };
        let input = new_slot(input_name, (3, side, side), &mut slot_of, &mut shapes)?;
        let mut weight = |name: &str, weights: &mut Vec<Vec<f32>>| -> Result<usize> {
            if let Some(&i) = weight_slot.get(name) {
                return Ok(i);
            }
            let Data::F32(v) = &floats(&g, name)?.data else { return model("weight type") };
            weights.push(v.clone());
            weight_slot.insert(name.to_string(), weights.len() - 1);
            Ok(weights.len() - 1)
        };
        let mut steps = Vec::new();
        for n in &g.nodes {
            let get = |i: usize| -> Result<usize> {
                let name = n.inputs.get(i).filter(|s| !s.is_empty()).ok_or_else(|| SegError::Model(format!("{} lacks input {i}", n.op)))?;
                slot_of.get(name).copied().ok_or_else(|| SegError::Model(format!("{} reads unknown `{name}`", n.op)))
            };
            let out = n.outputs.first().filter(|s| !s.is_empty()).ok_or_else(|| SegError::Model(format!("{} has no output", n.op)))?.clone();
            if n.outputs.len() != 1 {
                return model(format!("{} has more than one output", n.op));
            }
            let allowed: &[&str] = match n.op.as_str() {
                "Conv" => &["group", "kernel_shape", "strides", "pads", "dilations", "auto_pad"],
                "MaxPool" => &["kernel_shape", "strides", "pads", "ceil_mode", "dilations", "auto_pad", "storage_order"],
                "Resize" => &["mode", "coordinate_transformation_mode", "nearest_mode", "cubic_coeff_a", "exclude_outside", "extrapolation_value"],
                "Concat" => &["axis"],
                "Relu" | "Sigmoid" | "Add" => &[],
                op => return model(format!("the operator `{op}` is not supported")),
            };
            if let Some(a) = n.attrs.keys().find(|a| !allowed.contains(&a.as_str())) {
                return model(format!("{} attribute `{a}`", n.op));
            }
            if n.attrs.values().any(|a| matches!(a, Attr::Other)) {
                return model(format!("{} has an unreadable attribute", n.op));
            }
            let (step, shape) = match n.op.as_str() {
                "Conv" => {
                    let x = get(0)?;
                    let (ci, h, w) = shapes[x];
                    let wt = floats(&g, n.inputs.get(1).map_or("", String::as_str))?;
                    let [co, cg, kh, kw] = wt.dims.as_slice() else { return model("Conv weights must be 4-D") };
                    if n.int("group").unwrap_or(1) != 1 || *cg != ci {
                        return model("only ungrouped Conv is supported");
                    }
                    if n.string("auto_pad").is_some_and(|s| s != "NOTSET") {
                        return model("Conv automatic padding");
                    }
                    let s = pair(n, "strides", 1)?;
                    let d = pair(n, "dilations", 1)?;
                    let p = match n.ints("pads") {
                        None => [0; 4],
                        Some([a, b, c, e]) if [a, b, c, e].iter().all(|v| (0..=4096).contains(*v)) => {
                            [*a as usize, *b as usize, *c as usize, *e as usize]
                        }
                        Some(_) => return model("Conv pads"),
                    };
                    if s.0 == 0 || s.1 == 0 || d.0 == 0 || d.1 == 0 {
                        return model("Conv stride or dilation of zero");
                    }
                    let span = |size: usize, lo: usize, hi: usize, k: usize, d: usize, s: usize| {
                        (size + lo + hi)
                            .checked_sub(d * (k - 1) + 1)
                            .map(|v| v / s + 1)
                            .ok_or_else(|| SegError::Model("Conv kernel exceeds its input".into()))
                    };
                    let shape = (*co, span(h, p[0], p[2], *kh, d.0, s.0)?, span(w, p[1], p[3], *kw, d.1, s.1)?);
                    let wi = weight(&n.inputs[1], &mut weights)?;
                    let b = match n.inputs.get(2).filter(|s| !s.is_empty()) {
                        Some(name) => {
                            if floats(&g, name)?.dims != [*co] {
                                return model("Conv bias must be a channel vector");
                            }
                            Some(weight(name, &mut weights)?)
                        }
                        None => None,
                    };
                    (Step::Conv { x, y: 0, w: wi, b, co: *co, ci, k: (*kh, *kw), s, d, p }, shape)
                }
                "Relu" | "Sigmoid" => {
                    let x = get(0)?;
                    let st = if n.op == "Relu" { Step::Relu { x, y: 0 } } else { Step::Sigmoid { x, y: 0 } };
                    (st, shapes[x])
                }
                "MaxPool" => {
                    let x = get(0)?;
                    let (c, h, w) = shapes[x];
                    let k = pair(n, "kernel_shape", 1)?;
                    let s = pair(n, "strides", 1)?;
                    if n.ints("pads").is_some_and(|p| p.iter().any(|v| *v != 0))
                        || n.ints("dilations").is_some_and(|d| d.iter().any(|v| *v != 1))
                        || n.int("storage_order").unwrap_or(0) != 0
                        || n.string("auto_pad").is_some_and(|s| s != "NOTSET")
                        || k.0 == 0
                        || k.1 == 0
                        || s.0 == 0
                        || s.1 == 0
                        || h < k.0
                        || w < k.1
                    {
                        return model("this MaxPool padding, dilation or size");
                    }
                    let ceil = n.int("ceil_mode").unwrap_or(0) != 0;
                    let o = |size: usize, k: usize, s: usize| if ceil { (size - k).div_ceil(s) + 1 } else { (size - k) / s + 1 };
                    (Step::MaxPool { x, y: 0, k, s }, (c, o(h, k.0, s.0), o(w, k.1, s.1)))
                }
                "Resize" => {
                    let x = get(0)?;
                    let (c, ..) = shapes[x];
                    if n.string("mode") != Some("linear")
                        || !matches!(n.string("coordinate_transformation_mode"), Some("half_pixel" | "pytorch_half_pixel"))
                        || n.int("exclude_outside").unwrap_or(0) != 0
                    {
                        return model("Resize must be linear with half-pixel coordinates");
                    }
                    let sizes = n.inputs.get(3).filter(|s| !s.is_empty()).and_then(|s| g.weights.get(s));
                    let Some(graph::Weight { data: Data::I64(sz), .. }) = sizes else {
                        return model("Resize needs constant int64 sizes");
                    };
                    let [1, sc, oh, ow] = sz.as_slice() else { return model("Resize sizes must be [1, C, H, W]") };
                    if *sc as usize != c || !(1..=4096).contains(oh) || !(1..=4096).contains(ow) {
                        return model("Resize sizes");
                    }
                    if n.inputs.get(2).is_some_and(|s| !s.is_empty()) {
                        return model("Resize by both scales and sizes");
                    }
                    (Step::Resize { x, y: 0, h: *oh as usize, w: *ow as usize }, (c, *oh as usize, *ow as usize))
                }
                "Concat" => {
                    if n.int("axis").unwrap_or(1) != 1 {
                        return model("Concat only along channels");
                    }
                    let xs = (0..n.inputs.len()).map(get).collect::<Result<Vec<_>>>()?;
                    let (_, h, w) = shapes[*xs.first().ok_or_else(|| SegError::Model("empty Concat".into()))?];
                    if xs.iter().any(|&x| shapes[x].1 != h || shapes[x].2 != w) {
                        return model("Concat inputs differ in size");
                    }
                    let c = xs.iter().map(|&x| shapes[x].0).sum();
                    (Step::Concat { xs, y: 0 }, (c, h, w))
                }
                "Add" => {
                    let (a, b) = (get(0)?, get(1)?);
                    if shapes[a] != shapes[b] || n.inputs.len() != 2 {
                        return model("Add needs two equal shapes");
                    }
                    (Step::Add { a, b, y: 0 }, shapes[a])
                }
                op => return model(format!("the operator `{op}` is not supported")),
            };
            let y = new_slot(&out, shape, &mut slot_of, &mut shapes)?;
            steps.push(match step {
                Step::Conv { x, w, b, co, ci, k, s, d, p, .. } => Step::Conv { x, y, w, b, co, ci, k, s, d, p },
                Step::Relu { x, .. } => Step::Relu { x, y },
                Step::Sigmoid { x, .. } => Step::Sigmoid { x, y },
                Step::MaxPool { x, k, s, .. } => Step::MaxPool { x, y, k, s },
                Step::Resize { x, h, w, .. } => Step::Resize { x, y, h, w },
                Step::Concat { xs, .. } => Step::Concat { xs, y },
                Step::Add { a, b, .. } => Step::Add { a, b, y },
            });
        }
        let out_name = g.outputs.first().ok_or_else(|| SegError::Model("no output".into()))?;
        let output = *slot_of.get(out_name).ok_or_else(|| SegError::Model("the output is not computed".into()))?;
        if shapes[output].0 != 1 || shapes[output].1 != shapes[output].2 {
            return model("the output must be one square channel");
        }
        // each activation's last reader, so it can be dropped as soon as possible
        let mut last = vec![usize::MAX; shapes.len()];
        for (i, st) in steps.iter().enumerate() {
            for x in reads(st) {
                last[x] = i;
            }
        }
        let mut frees = vec![Vec::new(); steps.len()];
        for (slot, &i) in last.iter().enumerate() {
            if i != usize::MAX && slot != output {
                frees[i].push(slot);
            }
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
        Ok(SegNet { side, steps, weights, slots: shapes.len(), input, output, frees, threads })
    }

    /// The side of the square the model looks at.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Use at most `n` threads (1 = the calling thread only).
    pub fn set_threads(&mut self, n: usize) {
        self.threads = n.clamp(1, 64);
    }

    /// Probabilities (0..1), row-major over an `S' × S'` square covering the whole photo stretched
    /// to it, for 8-bit RGB pixels `rgb` (`w × h`, row-major).
    pub fn run(&self, rgb: &[u8], w: usize, h: usize) -> Result<(usize, Vec<f32>)> {
        if w == 0 || h == 0 || w > 65_536 || h > 65_536 || rgb.len() != w * h * 3 {
            return Err(SegError::Input("the pixels do not match the photo's size".into()));
        }
        let mut slots: Vec<Option<Map>> = vec![None; self.slots];
        slots[self.input] = Some(input(rgb, w, h, self.side));
        for (st, frees) in self.steps.iter().zip(&self.frees) {
            let (y, map) = self.step(st, &slots)?;
            slots[y] = Some(map);
            for &f in frees {
                slots[f] = None;
            }
        }
        let out = slots[self.output].take().ok_or_else(|| SegError::Model("no result".into()))?;
        Ok((out.h, out.data))
    }

    fn step(&self, st: &Step, slots: &[Option<Map>]) -> Result<(usize, Map)> {
        let get = |i: usize| slots[i].as_ref().ok_or_else(|| SegError::Model("an input was freed early".into()));
        Ok(match st {
            Step::Conv { x, y, w, b, co, ci, k, s, d, p } => {
                let m = get(*x)?;
                (*y, conv(m, &self.weights[*w], b.map(|b| self.weights[b].as_slice()), *co, *ci, *k, *s, *d, *p, self.threads)?)
            }
            Step::Relu { x, y } => {
                let mut m = get(*x)?.clone();
                m.data.iter_mut().for_each(|v| *v = v.max(0.0));
                (*y, m)
            }
            Step::Sigmoid { x, y } => {
                let mut m = get(*x)?.clone();
                m.data.iter_mut().for_each(|v| *v = 1.0 / (1.0 + (-*v).exp()));
                (*y, m)
            }
            Step::MaxPool { x, y, k, s } => (*y, maxpool(get(*x)?, *k, *s)),
            Step::Resize { x, y, h, w } => (*y, resize(get(*x)?, *h, *w)),
            Step::Concat { xs, y } => {
                let first = get(xs[0])?;
                let (h, w) = (first.h, first.w);
                let mut data = Vec::new();
                let mut c = 0;
                for &i in xs {
                    let m = get(i)?;
                    data.extend_from_slice(&m.data);
                    c += m.c;
                }
                (*y, Map { c, h, w, data })
            }
            Step::Add { a, b, y } => {
                let mut m = get(*a)?.clone();
                m.data.iter_mut().zip(&get(*b)?.data).for_each(|(v, b)| *v += b);
                (*y, m)
            }
        })
    }
}

fn reads(st: &Step) -> Vec<usize> {
    match st {
        Step::Conv { x, .. } | Step::Relu { x, .. } | Step::Sigmoid { x, .. } | Step::MaxPool { x, .. } | Step::Resize { x, .. } => vec![*x],
        Step::Concat { xs, .. } => xs.clone(),
        Step::Add { a, b, .. } => vec![*a, *b],
    }
}

/// The photo stretched to `side × side` (box-filtered when shrinking, as an antialiased
/// resize), normalized as the models were trained.
fn input(rgb: &[u8], w: usize, h: usize, side: usize) -> Map {
    let mut data = vec![0.0f32; 3 * side * side];
    let fx = w as f64 / side as f64;
    let fy = h as f64 / side as f64;
    for oy in 0..side {
        let (y0, y1) = span(oy, fy, h);
        for ox in 0..side {
            let (x0, x1) = span(ox, fx, w);
            let mut sum = [0.0f64; 3];
            for yy in y0..y1 {
                let row = &rgb[(yy * w + x0) * 3..(yy * w + x1) * 3];
                for &[r, g, b] in row.as_chunks::<3>().0 {
                    sum[0] += f64::from(r);
                    sum[1] += f64::from(g);
                    sum[2] += f64::from(b);
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f64 * 255.0;
            for c in 0..3 {
                data[c * side * side + oy * side + ox] = ((sum[c] / n) as f32 - MEAN[c]) / STD[c];
            }
        }
    }
    Map { c: 3, h: side, w: side, data }
}

/// The source pixels output cell `o` averages (at least one).
fn span(o: usize, f: f64, size: usize) -> (usize, usize) {
    let a = ((o as f64 * f).floor() as usize).min(size - 1);
    let b = (((o + 1) as f64 * f).ceil() as usize).clamp(a + 1, size);
    (a, b)
}

#[allow(clippy::too_many_arguments)]
fn conv(
    m: &Map,
    wt: &[f32],
    bias: Option<&[f32]>,
    co: usize,
    ci: usize,
    (kh, kw): (usize, usize),
    (sh, sw): (usize, usize),
    (dh, dw): (usize, usize),
    p: [usize; 4],
    threads: usize,
) -> Result<Map> {
    let oh = (m.h + p[0] + p[2] - dh * (kh - 1) - 1) / sh + 1;
    let ow = (m.w + p[1] + p[3] - dw * (kw - 1) - 1) / sw + 1;
    let n = oh * ow;
    let kk = ci * kh * kw;
    let mut out = vec![0.0f32; co * n];
    let blocks: Vec<(usize, usize)> = (0..n).step_by(BLOCK).map(|a| (a, (a + BLOCK).min(n))).collect();
    let per = blocks.len().div_ceil(threads.max(1));
    // every block writes its own columns of every output channel: collect, then place
    let results: Vec<Result<Vec<(usize, usize, Vec<f32>)>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = blocks
            .chunks(per.max(1))
            .map(|mine| {
                scope.spawn(move || {
                    let mut lower = Vec::new();
                    let shape_err = |e: ndarray::ShapeError| SegError::Model(e.to_string());
                    let mut done = Vec::with_capacity(mine.len());
                    for &(a, b) in mine {
                        let cols = b - a;
                        lower.clear();
                        lower.resize(kk * cols, 0.0f32);
                        for c in 0..ci {
                            let plane = &m.data[c * m.h * m.w..(c + 1) * m.h * m.w];
                            for ky in 0..kh {
                                for kx in 0..kw {
                                    let row = &mut lower[((c * kh + ky) * kw + kx) * cols..][..cols];
                                    // one output row (or the part of it in this block) at a time
                                    let mut o = a;
                                    while o < b {
                                        let (oy, ox0) = (o / ow, o % ow);
                                        let run = (ow - ox0).min(b - o);
                                        let dst = &mut row[o - a..o - a + run];
                                        let iy = (oy * sh + ky * dh) as isize - p[0] as isize;
                                        if iy < 0 || iy as usize >= m.h {
                                            dst.fill(0.0);
                                        } else {
                                            let src = &plane[iy as usize * m.w..(iy as usize + 1) * m.w];
                                            let x0 = (ox0 * sw + kx * dw) as isize - p[1] as isize;
                                            if sw == 1 {
                                                // a contiguous run: zeros where it hangs over the edges
                                                let lo = (-x0).clamp(0, run as isize) as usize;
                                                let hi = (m.w as isize - x0).clamp(lo as isize, run as isize) as usize;
                                                dst[..lo].fill(0.0);
                                                dst[hi..].fill(0.0);
                                                let from = (x0 + lo as isize) as usize;
                                                dst[lo..hi].copy_from_slice(&src[from..from + hi - lo]);
                                            } else {
                                                for (t, d) in dst.iter_mut().enumerate() {
                                                    let ix = x0 + (t * sw) as isize;
                                                    *d = if ix >= 0 && (ix as usize) < m.w { src[ix as usize] } else { 0.0 };
                                                }
                                            }
                                        }
                                        o += run;
                                    }
                                }
                            }
                        }
                        let mut prod = vec![0.0f32; co * cols];
                        let wa = ArrayView2::from_shape((co, kk), wt).map_err(shape_err)?;
                        let xb = ArrayView2::from_shape((kk, cols), &lower[..]).map_err(shape_err)?;
                        let mut yc = ArrayViewMut2::from_shape((co, cols), &mut prod[..]).map_err(shape_err)?;
                        general_mat_mul(1.0, &wa, &xb, 0.0, &mut yc);
                        done.push((a, b, prod));
                    }
                    Ok::<_, SegError>(done)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| model("a convolution thread failed"))).collect()
    });
    for (a, b, prod) in results.into_iter().collect::<Result<Vec<_>>>()?.into_iter().flatten() {
        let cols = b - a;
        for o in 0..co {
            let add = bias.map_or(0.0, |bias| bias[o]);
            let dst = &mut out[o * n + a..o * n + b];
            for (d, s) in dst.iter_mut().zip(&prod[o * cols..(o + 1) * cols]) {
                *d = s + add;
            }
        }
    }
    Ok(Map { c: co, h: oh, w: ow, data: out })
}

fn maxpool(m: &Map, (kh, kw): (usize, usize), (sh, sw): (usize, usize)) -> Map {
    let oh = (m.h - kh).div_ceil(sh) + 1;
    let ow = (m.w - kw).div_ceil(sw) + 1;
    let mut data = vec![0.0f32; m.c * oh * ow];
    for c in 0..m.c {
        let plane = &m.data[c * m.h * m.w..(c + 1) * m.h * m.w];
        for oy in 0..oh {
            let (y0, y1) = (oy * sh, (oy * sh + kh).min(m.h));
            for ox in 0..ow {
                let (x0, x1) = (ox * sw, (ox * sw + kw).min(m.w));
                let mut v = f32::NEG_INFINITY;
                for y in y0..y1 {
                    for x in x0..x1 {
                        v = v.max(plane[y * m.w + x]);
                    }
                }
                data[c * oh * ow + oy * ow + ox] = v;
            }
        }
    }
    Map { c: m.c, h: oh, w: ow, data }
}

/// Bilinear resize with half-pixel centres (ONNX `half_pixel` / `pytorch_half_pixel` for sizes above one).
fn resize(m: &Map, oh: usize, ow: usize) -> Map {
    let taps = |o: usize, out: usize, size: usize| -> (usize, usize, f32) {
        let src = if out == 1 { 0.0 } else { ((o as f32 + 0.5) * size as f32 / out as f32 - 0.5).max(0.0) };
        let i0 = (src.floor() as usize).min(size - 1);
        let i1 = (i0 + 1).min(size - 1);
        (i0, i1, src - i0 as f32)
    };
    let ys: Vec<_> = (0..oh).map(|o| taps(o, oh, m.h)).collect();
    let xs: Vec<_> = (0..ow).map(|o| taps(o, ow, m.w)).collect();
    let mut data = vec![0.0f32; m.c * oh * ow];
    for c in 0..m.c {
        let plane = &m.data[c * m.h * m.w..(c + 1) * m.h * m.w];
        let dst = &mut data[c * oh * ow..(c + 1) * oh * ow];
        for (oy, &(y0, y1, fy)) in ys.iter().enumerate() {
            for (ox, &(x0, x1, fx)) in xs.iter().enumerate() {
                let top = plane[y0 * m.w + x0] * (1.0 - fx) + plane[y0 * m.w + x1] * fx;
                let bot = plane[y1 * m.w + x0] * (1.0 - fx) + plane[y1 * m.w + x1] * fx;
                dst[oy * ow + ox] = top * (1.0 - fy) + bot * fy;
            }
        }
    }
    Map { c: m.c, h: oh, w: ow, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_matches_half_pixel_bilinear() {
        let m = Map { c: 1, h: 2, w: 2, data: vec![0.0, 1.0, 2.0, 3.0] };
        let r = resize(&m, 4, 4);
        // ONNX Runtime's linear/half_pixel answer for this input
        let want = [0.0, 0.25, 0.75, 1.0, 0.5, 0.75, 1.25, 1.5, 1.5, 1.75, 2.25, 2.5, 2.0, 2.25, 2.75, 3.0];
        for (a, b) in r.data.iter().zip(want) {
            assert!((a - b).abs() < 1e-6, "{:?}", r.data);
        }
    }

    #[test]
    fn maxpool_ceil_mode_keeps_the_edge() {
        let m = Map { c: 1, h: 3, w: 3, data: (0..9).map(|v| v as f32).collect() };
        let r = maxpool(&m, (2, 2), (2, 2));
        assert_eq!((r.h, r.w), (2, 2));
        assert_eq!(r.data, vec![4.0, 5.0, 7.0, 8.0]);
    }

    #[test]
    fn dilated_conv_reads_spread_taps() {
        // 1 channel 5x5 ramp, a 3x3 kernel picking only its corners, dilation 2, padding 2
        let m = Map { c: 1, h: 5, w: 5, data: (0..25).map(|v| v as f32).collect() };
        let mut k = vec![0.0; 9];
        k[0] = 1.0; // top-left tap
        let r = conv(&m, &k, Some(&[0.5]), 1, 1, (3, 3), (1, 1), (2, 2), [2, 2, 2, 2], 3).expect("conv");
        assert_eq!((r.h, r.w), (5, 5));
        // output (y, x) reads input (y - 2, x - 2)
        assert_eq!(r.data[2 * 5 + 2], 0.5);
        assert_eq!(r.data[4 * 5 + 3], 2.0 * 5.0 + 1.0 + 0.5);
        assert_eq!(r.data[0], 0.5);
    }
}
