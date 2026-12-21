//! Grabs a rectangle of the desktop through DXGI desktop duplication, which, unlike a GDI
//! BitBlt of the screen, includes what DirectComposition-presented windows show. The
//! discord-host proofs read Exo with a hosted stand-in guest through this.
//!
//! usage: exo-screen-grab --x 0 --y 0 --w 1280 --h 720 --out shot.png [--timeout 2000]

#[cfg(windows)]
fn main() {
    match grab::run() {
        Ok(()) => {}
        Err(e) => {
            eprintln!("exo-screen-grab: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("exo-screen-grab: Windows only");
    std::process::exit(1);
}

#[cfg(windows)]
mod grab {
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
        D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dxgi::{
        DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter, IDXGIDevice, IDXGIOutput, IDXGIOutput1,
        IDXGIOutputDuplication, IDXGIResource,
    };
    use windows::core::Interface;

    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::HMONITOR;

    struct Args {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        out: String,
        timeout: u32,
    }

    fn parse() -> Result<Args, String> {
        let raw: Vec<String> = std::env::args().skip(1).collect();
        let mut a = Args {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            out: "shot.png".into(),
            timeout: 2000,
        };
        let mut i = 0;
        while i < raw.len() {
            let key = raw[i].as_str();
            let mut val = || {
                i += 1;
                raw.get(i).cloned().unwrap_or_default()
            };
            match key {
                "--x" => a.x = val().parse().map_err(|e| format!("--x: {e}"))?,
                "--y" => a.y = val().parse().map_err(|e| format!("--y: {e}"))?,
                "--w" => a.w = val().parse().map_err(|e| format!("--w: {e}"))?,
                "--h" => a.h = val().parse().map_err(|e| format!("--h: {e}"))?,
                "--out" => a.out = val(),
                "--timeout" => a.timeout = val().parse().map_err(|e| format!("--timeout: {e}"))?,
                other => return Err(format!("unknown argument {other}")),
            }
            i += 1;
        }
        if a.w <= 0 || a.h <= 0 {
            return Err("--w and --h must be positive".into());
        }
        Ok(a)
    }

    pub fn run() -> Result<(), String> {
        let a = parse()?;
        unsafe { capture(&a) }
    }

    unsafe fn capture(a: &Args) -> Result<(), String> {
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let mut level = D3D_FEATURE_LEVEL_11_0;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            let device = device.ok_or("no d3d device")?;
            let context = context.ok_or("no d3d context")?;
            let dxgi: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;

            // The output the rectangle lives on, and its bounds on the desktop.
            let mut chosen: Option<(IDXGIOutput, RECT)> = None;
            let mut index = 0;
            let adapter: IDXGIAdapter =
                dxgi.GetAdapter().map_err(|e| format!("GetAdapter: {e}"))?;
            loop {
                let output = match adapter.EnumOutputs(index) {
                    Ok(o) => o,
                    Err(_) => break,
                };
                let desc = output.GetDesc().map_err(|e| format!("GetDesc: {e}"))?;
                let b = desc.DesktopCoordinates;
                if a.x >= b.left && a.x < b.right && a.y >= b.top && a.y < b.bottom {
                    chosen = Some((output, b));
                    break;
                }
                index += 1;
            }
            let (output, bounds) = chosen.ok_or("no output holds that rectangle")?;
            let output1: IDXGIOutput1 = output.cast().map_err(|e| format!("IDXGIOutput1: {e}"))?;
            let dup: IDXGIOutputDuplication = output1
                .DuplicateOutput(&device)
                .map_err(|e| format!("DuplicateOutput: {e}"))?;

            // The first frame after DuplicateOutput can be empty (nothing has been presented
            // through this duplication yet): take frames until one carries a presentation.
            let mut info;
            let mut resource: Option<IDXGIResource>;
            let mut tries = 0;
            loop {
                tries += 1;
                info = DXGI_OUTDUPL_FRAME_INFO::default();
                resource = None;
                match dup.AcquireNextFrame(a.timeout, &mut info, &mut resource) {
                    Ok(()) => {
                        if info.LastPresentTime != 0 || tries >= 12 {
                            break;
                        }
                        let _ = dup.ReleaseFrame();
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    }
                    Err(e) => return Err(format!("AcquireNextFrame (try {tries}): {e}")),
                }
            }
            eprintln!("frames taken: {tries}");
            let resource = resource.ok_or("no frame resource")?;
            let texture: ID3D11Texture2D = resource.cast().map_err(|e| format!("texture: {e}"))?;

            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.MipLevels = 1;
            desc.ArraySize = 1;
            let mut staging: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| format!("CreateTexture2D: {e}"))?;
            let staging = staging.ok_or("no staging texture")?;
            context.CopyResource(&staging, &texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Map: {e}"))?;

            // The rectangle, in the output's own pixels.
            let left = (a.x - bounds.left).max(0);
            let top = (a.y - bounds.top).max(0);
            let right = ((a.x - bounds.left) + a.w).min(desc.Width as i32);
            let bottom = ((a.y - bounds.top) + a.h).min(desc.Height as i32);
            let (w, h) = (
                (right - left).max(0) as usize,
                (bottom - top).max(0) as usize,
            );
            let mut px = vec![0u8; w * h * 4];
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData as *const u8;
            for row in 0..h {
                let src = base.add((top as usize + row) * pitch + left as usize * 4);
                let dst = px.as_mut_ptr().add(row * w * 4);
                std::ptr::copy_nonoverlapping(src, dst, w * 4);
            }
            context.Unmap(&staging, 0);
            drop(dup);

            // BGRA to RGBA for the encoder.
            for chunk in px.as_chunks_mut::<4>().0 {
                chunk.swap(0, 2);
            }
            let image: image::RgbaImage = image::ImageBuffer::from_raw(w as u32, h as u32, px)
                .ok_or("image buffer size mismatch")?;
            image
                .save(&a.out)
                .map_err(|e| format!("save {}: {e}", a.out))?;
            let _ = HMONITOR(std::ptr::null_mut());
            Ok(())
        }
    }
}
