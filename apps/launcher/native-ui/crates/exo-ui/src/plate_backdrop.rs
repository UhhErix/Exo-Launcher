use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub(crate) struct Region {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Where the plate's glass reads what is behind it. A plate kept out of captures reads its screen;
/// a plate that shows in clips would read itself there, so it reads the window under it instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Screen,
    WindowUnder,
}

pub(crate) struct Reader {
    stop: Arc<AtomicBool>,
    wake: mpsc::Sender<()>,
}

impl Reader {
    /// `late` runs once if no pixels came within [`LATE`] or the reader gave up: the plate then
    /// shows solid until pixels arrive, instead of nothing.
    pub(crate) fn start(
        screen: isize,
        source: Source,
        title: &'static str,
        deliver: impl Fn(Region) + Send + 'static,
        late: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (wake, woken) = mpsc::channel();
        let (flag, frames) = (stop.clone(), wake.clone());
        std::thread::Builder::new()
            .name("exo-plate-backdrop".into())
            .spawn(move || {
                let mut wait = Wait::new(&late);
                let result = imp::run(
                    screen, source, title, &flag, frames, woken, &deliver, &mut wait,
                );
                if let Err(error) = result {
                    eprintln!("overlay monitor glass: {error}");
                }
                if !flag.load(Ordering::Acquire) {
                    wait.give_up();
                }
            })
            .ok()?;
        Some(Self { stop, wake })
    }
}

pub(crate) const LATE: std::time::Duration = std::time::Duration::from_millis(1500);

pub(crate) struct Wait<'a> {
    since: std::time::Instant,
    delivered: bool,
    told: bool,
    late: &'a dyn Fn(),
}

impl<'a> Wait<'a> {
    pub(crate) fn new(late: &'a dyn Fn()) -> Self {
        Self {
            since: std::time::Instant::now(),
            delivered: false,
            told: false,
            late,
        }
    }

    pub(crate) fn delivered(&mut self) {
        self.delivered = true;
    }

    pub(crate) fn tick(&mut self) {
        if !self.delivered && self.since.elapsed() >= LATE {
            self.give_up();
        }
    }

    fn give_up(&mut self) {
        if !self.told {
            self.told = true;
            (self.late)();
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.send(());
    }
}

pub(crate) fn crop(monitor: [i32; 4], window: [i32; 4], content: (u32, u32)) -> Option<[u32; 4]> {
    let left = (window[0] - monitor[0]).max(0);
    let top = (window[1] - monitor[1]).max(0);
    let right = (window[2] - monitor[0]).min(content.0.min(i32::MAX as u32) as i32);
    let bottom = (window[3] - monitor[1]).min(content.1.min(i32::MAX as u32) as i32);
    (right > left && bottom > top).then(|| {
        [
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ]
    })
}

pub(crate) fn rgba_rows(bgra: &[u8], pitch: usize, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        let line = &bgra[row * pitch..row * pitch + w * 4];
        for px in line.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
    }
    out
}

#[cfg(not(windows))]
mod imp {
    use super::{Region, Source, Wait};
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run(
        _: isize,
        _: Source,
        _: &'static str,
        _: &AtomicBool,
        _: mpsc::Sender<()>,
        _: mpsc::Receiver<()>,
        _: &dyn Fn(Region),
        _: &mut Wait<'_>,
    ) -> Result<(), String> {
        Err("not available on this system".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::{Region, Source, Wait, crop, rgba_rows};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Graphics::Capture::{
        Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Foundation::{HMODULE, HWND, RECT};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
        D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
        ID3D11DeviceContext, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice, IDXGIFactory1, IDXGIOutput6,
    };
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GW_HWNDNEXT, GWL_EXSTYLE, GetWindow, GetWindowDisplayAffinity,
        GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, WDA_EXCLUDEFROMCAPTURE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    use windows::core::{HSTRING, IInspectable, Interface, PCWSTR, factory};

    const EVERY: Duration = Duration::from_millis(50);

    fn text<T>(what: &'static str) -> impl FnOnce(T) -> String
    where
        T: std::fmt::Display,
    {
        move |error| format!("{what}: {error}")
    }

    fn high_dynamic_range(screen: HMONITOR) -> bool {
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return false;
        };
        let mut a = 0;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(a) } {
            let mut o = 0;
            while let Ok(output) = unsafe { adapter.EnumOutputs(o) } {
                if let Ok(desc) = output
                    .cast::<IDXGIOutput6>()
                    .and_then(|six| unsafe { six.GetDesc1() })
                    && desc.Monitor == screen
                {
                    return desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                }
                o += 1;
            }
            a += 1;
        }
        false
    }

    fn plate_window(title: &HSTRING) -> Option<HWND> {
        let window = unsafe { FindWindowW(PCWSTR::null(), title) }.ok()?;
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
        (owner == unsafe { GetCurrentProcessId() }).then_some(window)
    }

    fn frame_bounds(window: HWND) -> Option<RECT> {
        let mut bounds = RECT::default();
        unsafe {
            DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut bounds).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
        }
        .ok()?;
        Some(bounds)
    }

    fn cloaked(window: HWND) -> bool {
        let mut cloaked = 0u32;
        unsafe {
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        }
        .is_ok()
            && cloaked != 0
    }

    // The first window below the plate in z-order that shows at its centre: the game, skipping
    // Exo's own windows, hidden or cloaked ones and click-through overlays of other apps.
    fn window_under(plate: HWND) -> Option<HWND> {
        let mut at = RECT::default();
        unsafe { GetWindowRect(plate, &mut at) }.ok()?;
        let (x, y) = ((at.left + at.right) / 2, (at.top + at.bottom) / 2);
        let own = unsafe { GetCurrentProcessId() };
        let mut next = unsafe { GetWindow(plate, GW_HWNDNEXT) }.ok();
        while let Some(window) = next {
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
            let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
            let mut place = RECT::default();
            let usable = owner != own
                && unsafe { IsWindowVisible(window).as_bool() }
                && !unsafe { IsIconic(window).as_bool() }
                && style & (WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0) == 0
                && !cloaked(window)
                && unsafe { GetWindowRect(window, &mut place) }.is_ok()
                && (place.left..place.right).contains(&x)
                && (place.top..place.bottom).contains(&y);
            if usable {
                return Some(window);
            }
            next = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
        }
        None
    }

    fn left_out_of_capture(window: HWND) -> bool {
        let mut affinity = 0;
        unsafe { GetWindowDisplayAffinity(window, &mut affinity) }.is_ok()
            && affinity == WDA_EXCLUDEFROMCAPTURE.0
    }

    struct Staging {
        texture: ID3D11Texture2D,
        size: (u32, u32),
    }

    fn staging(device: &ID3D11Device, size: (u32, u32)) -> Result<Staging, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut texture = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
            .map_err(text("read-back texture"))?;
        Ok(Staging {
            texture: texture.ok_or("read-back texture missing")?,
            size,
        })
    }

    fn copy(
        context: &ID3D11DeviceContext,
        frame: &Direct3D11CaptureFrame,
        into: &Staging,
        from: [u32; 4],
    ) -> Result<(), String> {
        let surface = frame.Surface().map_err(text("frame surface"))?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(text("frame access"))?;
        let texture: ID3D11Texture2D =
            unsafe { access.GetInterface() }.map_err(text("frame texture"))?;
        let part = D3D11_BOX {
            left: from[0],
            top: from[1],
            front: 0,
            right: from[0] + from[2],
            bottom: from[1] + from[3],
            back: 1,
        };
        unsafe {
            context.CopySubresourceRegion(&into.texture, 0, 0, 0, 0, &texture, 0, Some(&part))
        };
        Ok(())
    }

    fn take(
        context: &ID3D11DeviceContext,
        from: &Staging,
        size: (u32, u32),
    ) -> Result<Option<Region>, String> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let flags = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
        match unsafe { context.Map(&from.texture, 0, D3D11_MAP_READ, flags, Some(&mut mapped)) } {
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(None),
            result => result.map_err(text("read back"))?,
        }
        let pitch = mapped.RowPitch as usize;
        let rgba = unsafe {
            let bytes = std::slice::from_raw_parts(
                mapped.pData as *const u8,
                pitch * (size.1 as usize - 1) + size.0 as usize * 4,
            );
            rgba_rows(bytes, pitch, size.0, size.1)
        };
        unsafe { context.Unmap(&from.texture, 0) };
        Ok(Some(Region {
            width: size.0,
            height: size.1,
            rgba,
        }))
    }

    enum Next {
        Stop,
        Retarget,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Target {
        Screen(HMONITOR),
        Window(HWND),
    }

    struct Capture<'a> {
        device: &'a ID3D11Device,
        context: &'a ID3D11DeviceContext,
        shared: &'a IDirect3DDevice,
        plate_title: &'a HSTRING,
        stop: &'a AtomicBool,
        frames: &'a mpsc::Sender<()>,
        woken: &'a mpsc::Receiver<()>,
        deliver: &'a dyn Fn(Region),
    }

    fn plate_target(title: &HSTRING) -> Option<HWND> {
        plate_window(title).and_then(window_under)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run(
        screen: isize,
        source: Source,
        title: &'static str,
        stop: &AtomicBool,
        frames: mpsc::Sender<()>,
        woken: mpsc::Receiver<()>,
        deliver: &dyn Fn(Region),
        wait: &mut Wait<'_>,
    ) -> Result<(), String> {
        let monitor = HMONITOR(screen as *mut _);
        if high_dynamic_range(monitor) {
            return Err("the screen is in HDR; the plate stays solid".into());
        }
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(text("graphics device"))?;
        let device: ID3D11Device = device.ok_or("graphics device missing")?;
        let context: ID3D11DeviceContext = context.ok_or("graphics context missing")?;
        let dxgi: IDXGIDevice = device.cast().map_err(text("graphics device"))?;
        let shared: IInspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .map_err(text("capture device"))?;
        let shared: IDirect3DDevice = shared.cast().map_err(text("capture device"))?;
        let plate_title = HSTRING::from(title);
        let capture = Capture {
            device: &device,
            context: &context,
            shared: &shared,
            plate_title: &plate_title,
            stop,
            frames: &frames,
            woken: &woken,
            deliver,
        };
        loop {
            let target = match source {
                Source::Screen => Target::Screen(monitor),
                Source::WindowUnder => match plate_target(&plate_title) {
                    Some(window) => Target::Window(window),
                    None => {
                        match woken.recv_timeout(Duration::from_millis(250)) {
                            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                            Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                        if stop.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        wait.tick();
                        continue;
                    }
                },
            };
            match capture.session(target, wait)? {
                Next::Stop => return Ok(()),
                Next::Retarget => {}
            }
        }
    }

    impl Capture<'_> {
        fn origin(&self, target: Target, plate: HWND) -> Option<RECT> {
            match target {
                Target::Screen(monitor) => {
                    let mut on = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    (left_out_of_capture(plate)
                        && unsafe { GetMonitorInfoW(monitor, &mut on).as_bool() })
                    .then_some(on.rcMonitor)
                }
                Target::Window(window) => frame_bounds(window),
            }
        }

        fn session(&self, target: Target, wait: &mut Wait<'_>) -> Result<Next, String> {
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                .map_err(text("capture"))?;
            let item: GraphicsCaptureItem = match target {
                Target::Screen(screen) => unsafe { interop.CreateForMonitor(screen) }
                    .map_err(text("capture of the screen"))?,
                Target::Window(window) => match unsafe { interop.CreateForWindow(window) } {
                    Ok(item) => item,
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(500));
                        wait.tick();
                        return Ok(if self.stop.load(Ordering::Acquire) {
                            Next::Stop
                        } else {
                            Next::Retarget
                        });
                    }
                },
            };
            let mut size = item.Size().map_err(text("capture size"))?;
            let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(self.shared, format, 1, size)
                .map_err(text("frame pool"))?;
            let session = pool
                .CreateCaptureSession(&item)
                .map_err(text("capture session"))?;
            session
                .SetIsBorderRequired(false)
                .map_err(text("capture without a border"))?;
            session
                .SetMinUpdateInterval(TimeSpan {
                    Duration: EVERY.as_micros() as i64 * 10,
                })
                .map_err(text("capture at a slow rate"))?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let frames = self.frames.clone();
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = frames.send(());
                Ok(())
            }))
            .map_err(text("frame notice"))?;
            session.StartCapture().map_err(text("capture start"))?;

            let mut window = None;
            let mut buffer: Option<Staging> = None;
            let mut pending: Option<(u32, u32)> = None;
            let mut last: Option<Instant> = None;
            let mut checked = Instant::now();
            let result = loop {
                let rest = if pending.is_some() {
                    EVERY
                } else {
                    Duration::from_secs(1)
                };
                match self.woken.recv_timeout(rest) {
                    Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(Next::Stop),
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if let Some(since) = last.map(|at| at.elapsed())
                    && since < EVERY
                {
                    std::thread::sleep(EVERY - since);
                }
                if self.stop.load(Ordering::Acquire) {
                    break Ok(Next::Stop);
                }
                wait.tick();
                if let Target::Window(under) = target
                    && checked.elapsed() >= Duration::from_secs(1)
                {
                    checked = Instant::now();
                    if !unsafe { IsWindow(Some(under)).as_bool() }
                        || plate_target(self.plate_title).is_some_and(|now| now != under)
                    {
                        break Ok(Next::Retarget);
                    }
                }
                while self.woken.try_recv().is_ok() {}
                if let (Some(size), Some(from)) = (pending, buffer.as_ref()) {
                    match take(self.context, from, size) {
                        Ok(Some(region)) => {
                            pending = None;
                            last = Some(Instant::now());
                            wait.delivered();
                            (self.deliver)(region);
                        }
                        Ok(None) => continue,
                        Err(error) => break Err(error),
                    }
                }
                let mut latest = None;
                while let Ok(frame) = pool.TryGetNextFrame() {
                    if let Some(old) = latest.replace(frame) {
                        let _: windows::core::Result<()> = Direct3D11CaptureFrame::Close(&old);
                    }
                }
                let Some(frame) = latest else { continue };
                let content = frame.ContentSize().unwrap_or(size);
                if content.Width != size.Width || content.Height != size.Height {
                    size = SizeInt32 {
                        Width: content.Width.max(1),
                        Height: content.Height.max(1),
                    };
                    let _ = frame.Close();
                    if let Err(error) = pool.Recreate(self.shared, format, 1, size) {
                        break Err(format!("frame pool: {error}"));
                    }
                    continue;
                }
                if window.is_none() {
                    window = plate_window(self.plate_title);
                }
                let mut place = RECT::default();
                let origin = window
                    .filter(|w| unsafe {
                        IsWindowVisible(*w).as_bool() && GetWindowRect(*w, &mut place).is_ok()
                    })
                    .and_then(|w| self.origin(target, w));
                let part = origin.and_then(|on| {
                    crop(
                        [on.left, on.top, on.right, on.bottom],
                        [place.left, place.top, place.right, place.bottom],
                        (size.Width as u32, size.Height as u32),
                    )
                });
                let Some(part) = part else {
                    let _ = frame.Close();
                    continue;
                };
                if buffer.as_ref().is_none_or(|b| b.size != (part[2], part[3])) {
                    buffer = match staging(self.device, (part[2], part[3])) {
                        Ok(made) => Some(made),
                        Err(error) => {
                            let _ = frame.Close();
                            break Err(error);
                        }
                    };
                }
                let copied = buffer
                    .as_ref()
                    .ok_or_else(|| "read-back texture missing".to_string())
                    .and_then(|into| copy(self.context, &frame, into, part));
                let _ = frame.Close();
                match copied {
                    Ok(()) => pending = Some((part[2], part[3])),
                    Err(error) => break Err(error),
                }
            };
            let _ = session.Close();
            let _ = pool.Close();
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plate_is_cut_from_its_own_screen() {
        let screen = [0, 0, 2560, 1440];
        assert_eq!(
            crop(screen, [2340, 8, 2552, 38], (2560, 1440)),
            Some([2340, 8, 212, 30])
        );
        let second = [2560, 180, 4480, 1260];
        assert_eq!(
            crop(second, [2568, 188, 2700, 218], (1920, 1080)),
            Some([8, 8, 132, 30])
        );
        assert_eq!(
            crop(screen, [2500, -10, 2600, 20], (2560, 1440)),
            Some([2500, 0, 60, 20])
        );
        assert_eq!(crop(screen, [2600, 8, 2700, 38], (2560, 1440)), None);
        assert_eq!(crop(screen, [10, 8, 10, 38], (2560, 1440)), None);
    }

    #[test]
    fn rows_drop_their_padding_and_come_out_red_first_and_opaque() {
        let pitch = 12;
        let bgra = [
            1, 2, 3, 0, 4, 5, 6, 9, 0, 0, 0, 0, 7, 8, 9, 0, 10, 11, 12, 0,
        ];
        assert_eq!(
            rgba_rows(&bgra, pitch, 2, 2),
            [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]
        );
    }
}
