//! `.fomdm` model container shared by both models.
//!
//! Layout (little endian):
//! ```text
//! b"FOMDMDL1"
//! u32 header_len, header JSON (UTF-8)
//! u32 tensor_count
//! repeat: u16 name_len, name, u8 dtype (0=f32, 1=i8 row-scaled), u8 ndim, u32 dims[ndim],
//!         dtype 0: f32[prod(dims)]
//!         dtype 1: f32 scales[dims[0]], i8[prod(dims)]
//! u32 crc32 of everything above
//! ```
//! Written by `training/common/fomd_model.py`.

use crate::bail;
use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub enum TensorData {
    F32(Vec<f32>),
    I8 { q: Vec<i8>, scales: Vec<f32> },
}

#[derive(Debug, Clone)]
pub struct Tensor {
    pub name: String,
    pub shape: Vec<usize>,
    pub data: TensorData,
}

impl Tensor {
    pub fn len(&self) -> usize {
        self.shape.iter().product()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn row_len(&self) -> usize {
        self.shape.iter().skip(1).product::<usize>().max(1)
    }
    /// Full dequantized copy.
    pub fn to_f32(&self) -> Vec<f32> {
        match &self.data {
            TensorData::F32(v) => v.clone(),
            TensorData::I8 { q, scales } => {
                let rl = self.row_len();
                q.iter().enumerate().map(|(i, v)| *v as f32 * scales[i / rl]).collect()
            }
        }
    }
    /// Adds `weight * row r` into `acc` without dequantizing the whole tensor.
    pub fn add_row(&self, r: usize, weight: f32, acc: &mut [f32]) {
        let rl = self.row_len();
        match &self.data {
            TensorData::F32(v) => {
                for (a, x) in acc.iter_mut().zip(&v[r * rl..(r + 1) * rl]) {
                    *a += weight * x;
                }
            }
            TensorData::I8 { q, scales } => {
                let s = scales[r] * weight;
                for (a, x) in acc.iter_mut().zip(&q[r * rl..(r + 1) * rl]) {
                    *a += s * *x as f32;
                }
            }
        }
    }
    pub fn stored_bytes(&self) -> usize {
        match &self.data {
            TensorData::F32(v) => v.len() * 4,
            TensorData::I8 { q, scales } => q.len() + scales.len() * 4,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModelFile {
    pub header: serde_json::Value,
    pub tensors: Vec<Tensor>,
    pub file_bytes: usize,
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.pos + n > self.b.len() {
            bail!("model file truncated at byte {}", self.pos);
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32s(&mut self, n: usize) -> Result<Vec<f32>> {
        let raw = self.take(n * 4)?;
        Ok(raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
    }
}

impl ModelFile {
    pub fn parse(bytes: &[u8]) -> Result<ModelFile> {
        if bytes.len() < 16 || &bytes[..8] != b"FOMDMDL1" {
            bail!("not a FOMD model file");
        }
        let body = &bytes[..bytes.len() - 4];
        let want = u32::from_le_bytes(bytes[bytes.len() - 4..].try_into().unwrap());
        if crate::util::crc32(body) != want {
            bail!("model file checksum mismatch");
        }
        let mut r = Reader { b: body, pos: 8 };
        let hl = r.u32()? as usize;
        let header: serde_json::Value = serde_json::from_slice(r.take(hl)?)?;
        let n = r.u32()? as usize;
        let mut tensors = Vec::with_capacity(n);
        for _ in 0..n {
            let nl = r.u16()? as usize;
            let name = String::from_utf8(r.take(nl)?.to_vec()).map_err(|_| Error::new("bad tensor name"))?;
            let dtype = r.u8()?;
            let nd = r.u8()? as usize;
            let mut shape = Vec::with_capacity(nd);
            for _ in 0..nd {
                shape.push(r.u32()? as usize);
            }
            let count: usize = shape.iter().product();
            let data = match dtype {
                0 => TensorData::F32(r.f32s(count)?),
                1 => {
                    let rows = *shape.first().unwrap_or(&1);
                    let scales = r.f32s(rows)?;
                    let q = r.take(count)?.iter().map(|b| *b as i8).collect();
                    TensorData::I8 { q, scales }
                }
                d => bail!("unknown tensor dtype {d}"),
            };
            tensors.push(Tensor { name, shape, data });
        }
        if r.pos != body.len() {
            bail!("trailing bytes in model file");
        }
        Ok(ModelFile { header, tensors, file_bytes: bytes.len() })
    }

    pub fn get(&self, name: &str) -> Result<&Tensor> {
        self.tensors.iter().find(|t| t.name == name).ok_or_else(|| Error::new(format!("tensor `{name}` missing")))
    }

    pub fn header_usize(&self, key: &str) -> Result<usize> {
        self.header
            .get(key)
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
            .ok_or_else(|| Error::new(format!("header key `{key}` missing")))
    }

    pub fn header_f32(&self, key: &str, default: f32) -> f32 {
        self.header.get(key).and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(default)
    }

    /// Writes a model file (used by tests and to round-trip check the Python exporter).
    pub fn write(header: &serde_json::Value, tensors: &[Tensor]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"FOMDMDL1");
        let h = serde_json::to_vec(header).unwrap();
        b.extend_from_slice(&(h.len() as u32).to_le_bytes());
        b.extend_from_slice(&h);
        b.extend_from_slice(&(tensors.len() as u32).to_le_bytes());
        for t in tensors {
            b.extend_from_slice(&(t.name.len() as u16).to_le_bytes());
            b.extend_from_slice(t.name.as_bytes());
            match &t.data {
                TensorData::F32(_) => b.push(0),
                TensorData::I8 { .. } => b.push(1),
            }
            b.push(t.shape.len() as u8);
            for d in &t.shape {
                b.extend_from_slice(&(*d as u32).to_le_bytes());
            }
            match &t.data {
                TensorData::F32(v) => v.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes())),
                TensorData::I8 { q, scales } => {
                    scales.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
                    q.iter().for_each(|x| b.push(*x as u8));
                }
            }
        }
        let c = crate::util::crc32(&b);
        b.extend_from_slice(&c.to_le_bytes());
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let t = vec![
            Tensor { name: "a".into(), shape: vec![2, 2], data: TensorData::F32(vec![1., 2., 3., 4.]) },
            Tensor { name: "q".into(), shape: vec![2, 3], data: TensorData::I8 { q: vec![1, -2, 3, 4, 5, -6], scales: vec![0.5, 2.0] } },
        ];
        let bytes = ModelFile::write(&serde_json::json!({"name": "t"}), &t);
        let m = ModelFile::parse(&bytes).unwrap();
        assert_eq!(m.get("q").unwrap().to_f32(), vec![0.5, -1.0, 1.5, 8.0, 10.0, -12.0]);
        let mut acc = vec![0.0; 3];
        m.get("q").unwrap().add_row(1, 1.0, &mut acc);
        assert_eq!(acc, vec![8.0, 10.0, -12.0]);
        let mut bad = bytes.clone();
        bad[20] ^= 1;
        assert!(ModelFile::parse(&bad).is_err());
    }
}
