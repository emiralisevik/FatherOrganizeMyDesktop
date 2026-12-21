//! Embeds the application manifest (common controls v6, per-monitor DPI v2,
//! long paths, UTF-8 code page) and records whether trained model weights exist.
use std::path::Path;

/// Builds a Win32 .res file holding RT_ICON entries (ids 1..n) and one
/// RT_GROUP_ICON (id 1) from the bytes of a .ico file.
fn icon_res(ico: &[u8]) -> Option<Vec<u8>> {
    let u16le = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32le = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]);
    if ico.len() < 6 || u16le(0) != 0 || u16le(2) != 1 {
        return None;
    }
    let n = u16le(4) as usize;
    if n == 0 || ico.len() < 6 + 16 * n {
        return None;
    }
    fn entry(out: &mut Vec<u8>, typ: u16, id: u16, data: &[u8]) {
        let mut hdr = Vec::new();
        hdr.extend_from_slice(&(data.len() as u32).to_le_bytes());
        hdr.extend_from_slice(&32u32.to_le_bytes()); // header size
        hdr.extend_from_slice(&[0xFF, 0xFF]);
        hdr.extend_from_slice(&typ.to_le_bytes());
        hdr.extend_from_slice(&[0xFF, 0xFF]);
        hdr.extend_from_slice(&id.to_le_bytes());
        hdr.extend_from_slice(&0u32.to_le_bytes()); // data version
        hdr.extend_from_slice(&0x1030u16.to_le_bytes()); // MOVEABLE | PURE | DISCARDABLE
        hdr.extend_from_slice(&0x0409u16.to_le_bytes()); // en-US
        hdr.extend_from_slice(&0u32.to_le_bytes());
        hdr.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&hdr);
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let mut out = vec![0u8; 32];
    out[4] = 32; // the leading empty resource: DataSize 0, HeaderSize 32
    out[8..12].copy_from_slice(&[0xFF, 0xFF, 0, 0]);
    out[12..16].copy_from_slice(&[0xFF, 0xFF, 0, 0]);
    let mut group = Vec::new();
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(n as u16).to_le_bytes());
    for i in 0..n {
        let e = 6 + 16 * i;
        let size = u32le(e + 8) as usize;
        let off = u32le(e + 12) as usize;
        if off + size > ico.len() {
            return None;
        }
        entry(&mut out, 3, (i + 1) as u16, &ico[off..off + size]);
        group.extend_from_slice(&ico[e..e + 12]); // w, h, colors, reserved, planes, bitcount, bytes
        group.extend_from_slice(&((i + 1) as u16).to_le_bytes());
    }
    entry(&mut out, 14, 1, &group);
    Some(out)
}

fn main() {
    println!("cargo:rerun-if-changed=res/fomd.manifest");
    println!("cargo:rerun-if-changed=models/organizer.fomdm");
    println!("cargo:rerun-if-changed=models/inspector.fomdm");

    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows") && target.contains("msvc") {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("res").join("fomd.manifest");
        // Only the executable gets the manifest; test harnesses run without it.
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
        println!("cargo:rustc-link-arg-bins=/SUBSYSTEM:WINDOWS");
        println!("cargo:rustc-link-arg-bins=/ENTRY:mainCRTStartup");
        // Application icon: a compiled .res written here, so no resource compiler is needed.
        let ico = Path::new(env!("CARGO_MANIFEST_DIR")).join("res").join("fomd.ico");
        println!("cargo:rerun-if-changed=res/fomd.ico");
        if let Ok(bytes) = std::fs::read(&ico) {
            if let Some(res) = icon_res(&bytes) {
                let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("fomd_icon.res");
                std::fs::write(&out, res).unwrap();
                println!("cargo:rustc-link-arg-bins={}", out.display());
            } else {
                println!("cargo:warning=res/fomd.ico is not a valid .ico; building without an icon");
            }
        }
    }

    let out = std::env::var("OUT_DIR").unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("models");
    let mut code = String::new();
    for (konst, file) in [("ORGANIZER", "organizer.fomdm"), ("INSPECTOR", "inspector.fomdm")] {
        let p = root.join(file);
        if p.exists() {
            code.push_str(&format!(
                "pub const {konst}: Option<&[u8]> = Some(include_bytes!(r\"{}\"));\n",
                p.display()
            ));
        } else {
            code.push_str(&format!("pub const {konst}: Option<&[u8]> = None;\n"));
        }
    }
    std::fs::write(Path::new(&out).join("embedded_models.rs"), code).unwrap();
}
