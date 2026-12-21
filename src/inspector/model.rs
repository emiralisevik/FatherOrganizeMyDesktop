//! Inspector CNN inference: a few stride-2 3x3 convolutions, flatten, two
//! dense layers, sigmoid outputs (one per criterion). Weights are stored int8
//! per output channel and dequantized once at load (the network is tiny).

use super::analytic::NUM_CRITERIA;
use crate::bail;
use crate::error::Result;
use crate::model_format::ModelFile;

enum Layer {
    Conv { w: Vec<f32>, b: Vec<f32>, cout: usize, cin: usize, stride: usize },
    Dense { w: Vec<f32>, b: Vec<f32>, nout: usize, nin: usize, relu: bool },
}

pub struct InspectorModel {
    layers: Vec<Layer>,
    pub input: (usize, usize, usize),
    pub approve_overall: f32,
    pub approve_min: f32,
    pub blend_analytic: f32,
    pub version: String,
    pub file_bytes: usize,
}

impl InspectorModel {
    pub fn from_bytes(bytes: &[u8]) -> Result<InspectorModel> {
        let m = ModelFile::parse(bytes)?;
        if m.header.get("model").and_then(|v| v.as_str()) != Some("inspector") {
            bail!("not an inspector model");
        }
        let input = m.header.get("input").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as usize).collect::<Vec<_>>()).unwrap_or_default();
        if input.len() != 3 {
            bail!("inspector input shape missing");
        }
        let spec = m.header.get("layers").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let mut layers = Vec::new();
        for l in spec {
            let ty = l.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let name = l.get("name").and_then(|v| v.as_str()).unwrap_or("");
            match ty {
                "conv" => {
                    let w = m.get(&format!("{name}.w"))?;
                    let b = m.get(&format!("{name}.b"))?;
                    if w.shape.len() != 4 || w.shape[2] != 3 || w.shape[3] != 3 {
                        bail!("conv {name} must be 3x3");
                    }
                    layers.push(Layer::Conv {
                        cout: w.shape[0],
                        cin: w.shape[1],
                        stride: l.get("stride").and_then(|v| v.as_u64()).unwrap_or(2) as usize,
                        w: w.to_f32(),
                        b: b.to_f32(),
                    });
                }
                "dense" => {
                    let w = m.get(&format!("{name}.w"))?;
                    let b = m.get(&format!("{name}.b"))?;
                    layers.push(Layer::Dense {
                        nout: w.shape[0],
                        nin: w.shape[1],
                        relu: l.get("act").and_then(|v| v.as_str()) == Some("relu"),
                        w: w.to_f32(),
                        b: b.to_f32(),
                    });
                }
                other => bail!("unknown inspector layer `{other}`"),
            }
        }
        match layers.last() {
            Some(Layer::Dense { nout, .. }) if *nout == NUM_CRITERIA => {}
            _ => bail!("inspector must end in a dense layer with {NUM_CRITERIA} outputs"),
        }
        Ok(InspectorModel {
            layers,
            input: (input[0], input[1], input[2]),
            approve_overall: m.header_f32("approve_overall", 0.62),
            approve_min: m.header_f32("approve_min", 0.30),
            blend_analytic: m.header_f32("blend_analytic", 0.0),
            version: m.header.get("version").and_then(|v| v.as_str()).unwrap_or("?").to_string(),
            file_bytes: m.file_bytes,
        })
    }

    /// `x`: CHW tensor in 0..1. Returns sigmoid scores.
    pub fn predict(&self, x: &[f32]) -> Result<[f32; NUM_CRITERIA]> {
        let (c, h, w) = self.input;
        if x.len() != c * h * w {
            bail!("inspector input has wrong size");
        }
        let mut cur: Vec<f32> = x.iter().map(|v| v - 0.5).collect();
        let (mut cc, mut hh, mut ww) = (c, h, w);
        for layer in &self.layers {
            match layer {
                Layer::Conv { w: k, b, cout, cin, stride } => {
                    if *cin != cc {
                        bail!("inspector channel mismatch");
                    }
                    let oh = (hh + 2 - 3) / stride + 1;
                    let ow = (ww + 2 - 3) / stride + 1;
                    let mut out = vec![0f32; cout * oh * ow];
                    for o in 0..*cout {
                        let ob = &mut out[o * oh * ow..(o + 1) * oh * ow];
                        ob.iter_mut().for_each(|v| *v = b[o]);
                        for i in 0..cc {
                            let inp = &cur[i * hh * ww..(i + 1) * hh * ww];
                            let kk = &k[(o * cc + i) * 9..(o * cc + i) * 9 + 9];
                            for oy in 0..oh {
                                for ky in 0..3 {
                                    let iy = (oy * stride + ky) as isize - 1;
                                    if iy < 0 || iy >= hh as isize {
                                        continue;
                                    }
                                    let row = &inp[iy as usize * ww..(iy as usize + 1) * ww];
                                    for ox in 0..ow {
                                        let mut acc = 0.0;
                                        for kx in 0..3 {
                                            let ix = (ox * stride + kx) as isize - 1;
                                            if ix >= 0 && (ix as usize) < ww {
                                                acc += row[ix as usize] * kk[ky * 3 + kx];
                                            }
                                        }
                                        ob[oy * ow + ox] += acc;
                                    }
                                }
                            }
                        }
                        ob.iter_mut().for_each(|v| *v = v.max(0.0));
                    }
                    cur = out;
                    cc = *cout;
                    hh = oh;
                    ww = ow;
                }
                Layer::Dense { w: wt, b, nout, nin, relu } => {
                    if cur.len() != *nin {
                        bail!("inspector dense input mismatch: {} vs {}", cur.len(), nin);
                    }
                    let mut out = vec![0f32; *nout];
                    for (o, v) in out.iter_mut().enumerate() {
                        *v = b[o] + wt[o * nin..(o + 1) * nin].iter().zip(&cur).map(|(a, b)| a * b).sum::<f32>();
                        if *relu {
                            *v = v.max(0.0);
                        }
                    }
                    cur = out;
                    cc = cur.len();
                    hh = 1;
                    ww = 1;
                }
            }
        }
        let mut res = [0f32; NUM_CRITERIA];
        for (r, v) in res.iter_mut().zip(cur) {
            *r = 1.0 / (1.0 + (-v).exp());
        }
        Ok(res)
    }
}
