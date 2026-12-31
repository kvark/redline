use std::path::Path;

// WebGL is happier with a smaller map.
const SKY_SIZE: (u32, u32) = if cfg!(target_arch = "wasm32") {
    (512, 256)
} else {
    (1024, 512)
};

/// Keep the original raw texture for the default Equator start so its frame
/// remains byte-identical. Other starts use the reusable file-backed sky.
pub fn init(
    engine: &mut blade_engine::Engine,
    assets: &Path,
    cached: &mut Vec<crate::menu::MapId>,
    map: crate::menu::MapId,
) {
    if map == crate::menu::MapId::MarsClassic {
        let (sky_w, sky_h) = SKY_SIZE;
        engine.create_environment_map(
            "mars-sky",
            sky_w,
            sky_h,
            &crate::mars_sky::sky(sky_w, sky_h),
        );
    } else {
        set_circuit_sky(engine, assets, cached, map);
    }
}

/// Blade caches file-backed environment textures by path. Keep one lossless
/// float image per circuit and reactivate it on later visits.
pub fn set_circuit_sky(
    engine: &mut blade_engine::Engine,
    assets: &Path,
    cached: &mut Vec<crate::menu::MapId>,
    map: crate::menu::MapId,
) {
    let rel = format!("generated/sky-{}.exr", map.key());
    if !cached.contains(&map) {
        let (sky_w, sky_h) = SKY_SIZE;
        let pixels = if map == crate::menu::MapId::MarsClassic {
            crate::mars_sky::sky(sky_w, sky_h)
        } else {
            crate::mars_sky::sky_look(sky_w, sky_h, crate::look::look(map))
        };
        let bytes = encode_exr(sky_w, sky_h, &pixels);
        let path = assets.join(&rel);
        #[cfg(target_arch = "wasm32")]
        blade_engine::vfs::mount(&path, bytes);
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("failed to create sky directory");
            }
            std::fs::write(&path, bytes).expect("failed to write circuit sky");
        }
        cached.push(map);
    }
    engine.set_environment_map(&rel);
}

fn encode_exr(width: u32, height: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
    fn attr(out: &mut Vec<u8>, name: &str, kind: &str, value: &[u8]) {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        out.extend_from_slice(kind.as_bytes());
        out.push(0);
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0]);
    let mut channels = Vec::new();
    for name in [b'B', b'G', b'R'] {
        channels.extend_from_slice(&[name, 0]);
        channels.extend_from_slice(&2u32.to_le_bytes()); // 32-bit float
        channels.extend_from_slice(&[0; 4]);
        channels.extend_from_slice(&1u32.to_le_bytes());
        channels.extend_from_slice(&1u32.to_le_bytes());
    }
    channels.push(0);
    attr(&mut out, "channels", "chlist", &channels);
    attr(&mut out, "compression", "compression", &[0]);
    let mut window = Vec::new();
    for v in [0, 0, width - 1, height - 1] {
        window.extend_from_slice(&v.to_le_bytes());
    }
    attr(&mut out, "dataWindow", "box2i", &window);
    attr(&mut out, "displayWindow", "box2i", &window);
    attr(&mut out, "lineOrder", "lineOrder", &[0]);
    attr(&mut out, "pixelAspectRatio", "float", &1.0f32.to_le_bytes());
    attr(&mut out, "screenWindowCenter", "v2f", &[0; 8]);
    attr(
        &mut out,
        "screenWindowWidth",
        "float",
        &1.0f32.to_le_bytes(),
    );
    out.push(0);

    let line_size = width as usize * 12;
    let start = out.len() + height as usize * 8;
    out.reserve(height as usize * (16 + line_size));
    for y in 0..height as usize {
        let offset = start + y * (8 + line_size);
        out.extend_from_slice(&(offset as u64).to_le_bytes());
    }
    let lut: [[u8; 4]; 256] = std::array::from_fn(|i| (i as f32 / 255.0).to_le_bytes());
    for (y, row) in pixels.chunks_exact(width as usize).enumerate() {
        out.extend_from_slice(&(y as u32).to_le_bytes());
        out.extend_from_slice(&(line_size as u32).to_le_bytes());
        for channel in [2, 1, 0] {
            for pixel in row {
                out.extend_from_slice(&lut[pixel[channel] as usize]);
            }
        }
    }
    out
}
