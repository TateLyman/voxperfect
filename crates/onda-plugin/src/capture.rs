//! A live picture of the DAW's window, on the graphics card the whole way when Windows allows it.
use onda_core::booth::Booth;
use windows::core::Interface;
use windows::Foundation::Metadata::ApiInformation;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Direct3D12, Dxgi::Common::*, Dxgi::*, Gdi::*};
use windows::Win32::System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop};
use windows::Win32::UI::WindowsAndMessaging::*;

type R<T> = windows::core::Result<T>;

pub struct Capture { pub window: isize, by: By }
enum By { Card(Card), Paint(Paint) }

impl Capture {
    pub fn new(window: isize, booth: &Booth) -> Option<Capture> {
        let h = HWND(window as *mut _);
        let by = match Card::new(h, booth) {
            Ok(c) => { crate::log(&format!("capture: graphics capture, {}", if c.share.is_some() { "shared textures" } else { "copies" })); By::Card(c) }
            Err(e) => { crate::log(&format!("capture: painting instead ({e})")); By::Paint(Paint::new(h)?) }
        };
        Some(Capture { window, by })
    }
    /// Puts the newest picture into the booth; true when there was one.
    pub fn update(&mut self, booth: &mut Booth) -> bool {
        match &mut self.by {
            By::Card(c) => match c.update(booth) {
                Ok(b) => b,
                Err(e) => { crate::log(&format!("capture frame: {e}")); false }
            },
            By::Paint(p) => p.update(booth),
        }
    }
}

/// Windows.Graphics.Capture. Frames arrive on D3D11 and cross to D3D12 through shared textures.
struct Card {
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    _item: GraphicsCaptureItem,
    size: SizeInt32,
    share: Option<Share>,
    stage: Option<(ID3D11Texture2D, u32, u32)>,
}

struct Share { fence: ID3D11Fence, fence12: Direct3D12::ID3D12Fence, value: u64, slots: Vec<(ID3D11Texture2D, wgpu::Texture)>, w: u32, h: u32, turn: usize }

impl Drop for Card {
    fn drop(&mut self) { let _ = self.session.Close(); let _ = self.pool.Close(); }
}

impl Card {
    fn new(window: HWND, booth: &Booth) -> R<Card> {
        unsafe {
            if !GraphicsCaptureSession::IsSupported()? { return Err(E_NOTIMPL.into()) }
            // the same adapter as the renderer, or the textures cannot be shared
            let luid = booth.eng.device.as_hal::<wgpu::hal::api::Dx12>().map(|d| d.raw_device().GetAdapterLuid());
            let adapter: Option<IDXGIAdapter> = luid.and_then(|l| CreateDXGIFactory1::<IDXGIFactory4>().ok()?.EnumAdapterByLuid(l).ok());
            let (mut d3d, mut ctx) = (None, None);
            let kind = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
            let go = |a: Option<&IDXGIAdapter>, k, d: &mut Option<ID3D11Device>, c: &mut Option<ID3D11DeviceContext>| D3D11CreateDevice(a, k, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(d), None, Some(c));
            if go(adapter.as_ref(), kind, &mut d3d, &mut ctx).is_err() { go(None, D3D_DRIVER_TYPE_WARP, &mut d3d, &mut ctx)? }
            let (d3d, ctx) = (d3d.unwrap(), ctx.unwrap());
            let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)?.cast()?;
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(window)?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let has = |p: &str| ApiInformation::IsPropertyPresent(&"Windows.Graphics.Capture.GraphicsCaptureSession".into(), &p.into()).unwrap_or(false);
            if has("IsCursorCaptureEnabled") { let _ = session.SetIsCursorCaptureEnabled(false); }
            if has("IsBorderRequired") {
                // without this grant Windows draws a yellow frame around the DAW, in every recording too
                let grant = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)?.join()?;
                if grant != AppCapabilityAccessStatus::Allowed && std::env::var_os("ONDA_ANY_BORDER").is_none() {
                    crate::log(&format!("capture: Windows wants a border here ({})", grant.0));
                    return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
                }
                session.SetIsBorderRequired(false)?;
            } else {
                // Windows 10 would draw a yellow frame around the DAW, so paint instead
                return Err(E_NOTIMPL.into());
            }
            session.StartCapture()?;
            let share = match Share::fence(&d3d, booth) { Ok(s) => Some(s), Err(e) => { crate::log(&format!("capture: no shared fence ({e})")); None } };
            Ok(Card { d3d, ctx, winrt, pool, session, _item: item, size, share, stage: None })
        }
    }

    fn update(&mut self, booth: &mut Booth) -> R<bool> {
        let mut frame = None;
        while let Ok(f) = self.pool.TryGetNextFrame() { frame = Some(f) }
        let Some(frame) = frame else { return Ok(false) };
        let size = frame.ContentSize()?;
        if size != self.size && size.Width > 0 && size.Height > 0 {
            self.size = size;
            drop(frame);
            self.pool.Recreate(&self.winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
            return Ok(false);
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let from: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let (w, h) = (size.Width as u32, size.Height as u32);
        if let Some(s) = &mut self.share {
            match s.pass(&self.d3d, &self.ctx, &from, w, h, booth) {
                Ok(()) => return Ok(true),
                Err(e) => { crate::log(&format!("capture: sharing failed, copying ({e})")); self.share = None }
            }
        }
        self.copy(&from, w, h, booth)?;
        Ok(true)
    }

    /// Through main memory: slower, but works everywhere.
    fn copy(&mut self, from: &ID3D11Texture2D, w: u32, h: u32, booth: &mut Booth) -> R<()> {
        unsafe {
            if !matches!(&self.stage, Some((_, a, b)) if *a == w && *b == h) {
                let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
                let mut t = None;
                self.d3d.CreateTexture2D(&d, None, Some(&mut t))?;
                self.stage = Some((t.unwrap(), w, h));
            }
            let t = &self.stage.as_ref().unwrap().0;
            let part = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            self.ctx.CopySubresourceRegion(t, 0, 0, 0, 0, from, 0, Some(&part));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut px = vec![0u8; (w * h * 4) as usize];
            for y in 0..h as usize {
                std::ptr::copy_nonoverlapping((m.pData as *const u8).add(y * m.RowPitch as usize), px.as_mut_ptr().add(y * w as usize * 4), w as usize * 4);
            }
            self.ctx.Unmap(t, 0);
            booth.eng.upload_daw(w, h, true, &px);
        }
        Ok(())
    }
}

impl Share {
    fn fence(d3d: &ID3D11Device, booth: &Booth) -> R<Share> {
        unsafe {
            let dev = booth.eng.device.as_hal::<wgpu::hal::api::Dx12>().ok_or(E_NOINTERFACE)?;
            let mut fence: Option<ID3D11Fence> = None;
            d3d.cast::<ID3D11Device5>()?.CreateFence(0, D3D11_FENCE_FLAG_SHARED, &mut fence)?;
            let fence = fence.unwrap();
            let h = fence.CreateSharedHandle(None, GENERIC_ALL.0, None)?;
            let mut f12: Option<Direct3D12::ID3D12Fence> = None;
            let r = dev.raw_device().OpenSharedHandle(h, &mut f12);
            let _ = CloseHandle(h);
            r?;
            Ok(Share { fence, fence12: f12.unwrap(), value: 0, slots: vec![], w: 0, h: 0, turn: 0 })
        }
    }

    fn pass(&mut self, d3d: &ID3D11Device, ctx: &ID3D11DeviceContext, from: &ID3D11Texture2D, w: u32, h: u32, booth: &mut Booth) -> R<()> {
        unsafe {
            if (self.w, self.h) != (w, h) {
                self.slots.clear();
                for _ in 0..3 { self.slots.push(Self::slot(d3d, w, h, booth)?) }
                (self.w, self.h) = (w, h);
            }
            self.turn = (self.turn + 1) % self.slots.len();
            let (t11, t12) = &self.slots[self.turn];
            let part = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            ctx.CopySubresourceRegion(t11, 0, 0, 0, 0, from, 0, Some(&part));
            self.value += 1;
            ctx.cast::<ID3D11DeviceContext4>()?.Signal(&self.fence, self.value)?;
            ctx.Flush();
            {
                let q = booth.eng.queue.as_hal::<wgpu::hal::api::Dx12>().ok_or(E_NOINTERFACE)?;
                q.add_wait_fence(self.fence12.clone(), self.value);
            }
            let mut e = booth.eng.device.create_command_encoder(&Default::default());
            let to = booth.eng.daw_target(w, h, true);
            e.copy_texture_to_texture(t12.as_image_copy(), to.as_image_copy(), wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
            booth.eng.queue.submit([e.finish()]);
        }
        Ok(())
    }

    unsafe fn slot(d3d: &ID3D11Device, w: u32, h: u32, booth: &Booth) -> R<(ID3D11Texture2D, wgpu::Texture)> {
        let d = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | D3D11_RESOURCE_MISC_SHARED.0) as u32, ..Default::default()
        };
        let mut t = None;
        d3d.CreateTexture2D(&d, None, Some(&mut t))?;
        let t: ID3D11Texture2D = t.unwrap();
        let h11 = t.cast::<IDXGIResource1>()?.CreateSharedHandle(None, DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0, None)?;
        let mut res: Option<Direct3D12::ID3D12Resource> = None;
        let r = {
            let dev = booth.eng.device.as_hal::<wgpu::hal::api::Dx12>().ok_or(E_NOINTERFACE)?;
            dev.raw_device().OpenSharedHandle(h11, &mut res)
        };
        let _ = CloseHandle(h11);
        r?;
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let hal = wgpu::hal::dx12::Device::texture_from_raw(res.unwrap(), format, wgpu::TextureDimension::D2, size, 1, 1, None);
        let desc = wgpu::TextureDescriptor { label: Some("daw shared"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::COPY_SRC, view_formats: &[], texture_binding_view_dimension: None };
        Ok((t, booth.eng.device.create_texture_from_hal::<wgpu::hal::api::Dx12>(hal, &desc, wgpu_types::TextureUses::COPY_SRC, true)))
    }
}

/// The old way: ask GDI for the window's pixels, a few times a second.
struct Paint { window: HWND, dc: HDC, bmp: HBITMAP, bits: *mut u8, w: i32, h: i32, last: std::time::Instant }

impl Paint {
    fn new(window: HWND) -> Option<Paint> {
        Some(Paint { window, dc: unsafe { CreateCompatibleDC(None) }, bmp: HBITMAP::default(), bits: std::ptr::null_mut(), w: 0, h: 0, last: std::time::Instant::now() - std::time::Duration::from_secs(1) })
    }
    fn update(&mut self, booth: &mut Booth) -> bool {
        if self.last.elapsed().as_millis() < 45 { return false }
        self.last = std::time::Instant::now();
        unsafe {
            // the same rectangle the overlay covers: the visible frame without the drop shadow
            let (Some(v), mut o) = (crate::win::frame_of(self.window), RECT::default()) else { return false };
            if GetWindowRect(self.window, &mut o).is_err() { return false }
            let (w, h) = (v.right - v.left, v.bottom - v.top);
            if w < 16 || h < 16 { return false }
            if (w, h) != (self.w, self.h) {
                let mut b = BITMAPINFO::default();
                b.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
                let mut bits = std::ptr::null_mut();
                let Ok(n) = CreateDIBSection(Some(self.dc), &b, DIB_RGB_COLORS, &mut bits, None, 0) else { return false };
                SelectObject(self.dc, n.into());
                if !self.bmp.is_invalid() { let _ = DeleteObject(self.bmp.into()); }
                (self.bmp, self.bits, self.w, self.h) = (n, bits as *mut u8, w, h);
            }
            let src = GetWindowDC(Some(self.window));
            let ok = BitBlt(self.dc, 0, 0, w, h, Some(src), v.left - o.left, v.top - o.top, SRCCOPY).is_ok();
            ReleaseDC(Some(self.window), src);
            let _ = GdiFlush();
            if ok { booth.eng.upload_daw(w as u32, h as u32, true, std::slice::from_raw_parts(self.bits, (w * h * 4) as usize)) }
            ok
        }
    }
}

impl Drop for Paint {
    fn drop(&mut self) { unsafe { let _ = DeleteDC(self.dc); if !self.bmp.is_invalid() { let _ = DeleteObject(self.bmp.into()); } } }
}

