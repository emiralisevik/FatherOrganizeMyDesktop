//! Organizer inference: fastText-style hashed embedding bag + one hidden layer,
//! two heads (category, placement). The embedding table is kept int8 in memory.

use super::features::{dense_features, hashed_features, ItemRecord, DENSE_DIM};
use crate::bail;
use crate::error::Result;
use crate::model_format::{ModelFile, Tensor};
use crate::types::Category;

pub struct OrganizerModel {
    pub buckets: usize,
    pub dim: usize,
    pub hidden: usize,
    emb: Tensor,
    w1: Vec<f32>,
    b1: Vec<f32>,
    wc: Vec<f32>,
    bc: Vec<f32>,
    wp: Vec<f32>,
    bp: Vec<f32>,
    pub threshold: f32,
    pub version: String,
    pub file_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct RawPrediction {
    pub category_probs: [f32; 19],
    pub placement_probs: [f32; 3],
}

fn softmax_masked(logits: &mut [f32], allowed: &dyn Fn(usize) -> bool) {
    let mut max = f32::NEG_INFINITY;
    for (i, l) in logits.iter().enumerate() {
        if allowed(i) && *l > max {
            max = *l;
        }
    }
    let mut sum = 0.0;
    for (i, l) in logits.iter_mut().enumerate() {
        if allowed(i) {
            *l = (*l - max).exp();
            sum += *l;
        } else {
            *l = 0.0;
        }
    }
    if sum > 0.0 {
        logits.iter_mut().for_each(|l| *l /= sum);
    }
}

fn matvec(w: &[f32], b: &[f32], x: &[f32], out: &mut [f32]) {
    let n = x.len();
    for (o, (row, bias)) in out.iter_mut().zip(w.chunks_exact(n).zip(b)) {
        *o = bias + row.iter().zip(x).map(|(a, b)| a * b).sum::<f32>();
    }
}

impl OrganizerModel {
    pub fn from_bytes(bytes: &[u8]) -> Result<OrganizerModel> {
        let m = ModelFile::parse(bytes)?;
        if m.header.get("model").and_then(|v| v.as_str()) != Some("organizer") {
            bail!("not an organizer model");
        }
        let buckets = m.header_usize("buckets")?;
        let dim = m.header_usize("dim")?;
        let hidden = m.header_usize("hidden")?;
        if m.header_usize("dense_dim")? != DENSE_DIM {
            bail!("organizer model dense_dim mismatch");
        }
        let cats: Vec<String> = m
            .header
            .get("categories")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let expected: Vec<String> = Category::ALL.iter().map(|c| c.as_str().to_string()).collect();
        if cats != expected {
            bail!("organizer model category order mismatch");
        }
        let emb = m.get("emb")?.clone();
        if emb.shape != vec![buckets, dim] {
            bail!("emb shape mismatch");
        }
        let get = |n: &str, len: usize| -> Result<Vec<f32>> {
            let t = m.get(n)?;
            if t.len() != len {
                bail!("tensor {n} has {} values, expected {len}", t.len());
            }
            Ok(t.to_f32())
        };
        let input = dim + DENSE_DIM;
        Ok(OrganizerModel {
            buckets,
            dim,
            hidden,
            w1: get("w1", hidden * input)?,
            b1: get("b1", hidden)?,
            wc: get("wc", 19 * hidden)?,
            bc: get("bc", 19)?,
            wp: get("wp", 3 * hidden)?,
            bp: get("bp", 3)?,
            emb,
            threshold: m.header_f32("confidence_threshold", 0.55),
            version: m.header.get("version").and_then(|v| v.as_str()).unwrap_or("?").to_string(),
            file_bytes: m.file_bytes,
        })
    }

    pub fn predict(&self, r: &ItemRecord) -> RawPrediction {
        let idx = hashed_features(r, self.buckets);
        let mut x = vec![0f32; self.dim + DENSE_DIM];
        if !idx.is_empty() {
            let w = 1.0 / idx.len() as f32;
            for i in &idx {
                self.emb.add_row(*i as usize, w, &mut x[..self.dim]);
            }
        }
        x[self.dim..].copy_from_slice(&dense_features(r));
        let mut h = vec![0f32; self.hidden];
        matvec(&self.w1, &self.b1, &x, &mut h);
        h.iter_mut().for_each(|v| *v = v.max(0.0));
        let mut c = [0f32; 19];
        matvec(&self.wc, &self.bc, &h, &mut c);
        let app = r.kind_enum().is_app();
        softmax_masked(&mut c, &|i| (i < Category::NUM_APP) == app);
        let mut p = [0f32; 3];
        matvec(&self.wp, &self.bp, &h, &mut p);
        softmax_masked(&mut p, &|_| true);
        RawPrediction { category_probs: c, placement_probs: p }
    }
}
