use super::Rect;
use std::{
    sync::mpsc::{sync_channel, Receiver},
    time::Duration,
};
use windows::{
    core::{Error, Interface, Result},
    Foundation::TypedEventHandler,
    Graphics::Imaging::SoftwareBitmap,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Storage::Streams::{Buffer, DataReader},
    Win32::{
        Foundation::E_FAIL,
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
    },
};

pub(super) fn device() -> Result<IDirect3DDevice> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let dxgi: IDXGIDevice = device.unwrap().cast()?;
        CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()
    }
}

pub(super) struct Pending {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    arrived: Receiver<Result<Direct3D11CaptureFrame>>,
    size: SizeInt32,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Pending {
    pub(super) fn start(
        device: &IDirect3DDevice,
        item: GraphicsCaptureItem,
        bounds: Rect,
    ) -> Result<Self> {
        let size = item.Size()?;
        if size.Width <= 0
            || size.Height <= 0
            || bounds.right.checked_sub(bounds.left) != Some(size.Width)
            || bounds.bottom.checked_sub(bounds.top) != Some(size.Height)
        {
            return Err(resized());
        }
        // Hold the only buffer until readback, including while other displays start.
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let (ready, arrived) = sync_channel(1);
        let pending = Self {
            pool,
            session,
            arrived,
            size,
        };
        pending
            .pool
            .FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, _>::new(
                move |pool, _| {
                    let _ = ready.try_send(pool.ok()?.TryGetNextFrame());
                    Ok(())
                },
            ))?;
        pending.session.SetIsCursorCaptureEnabled(false)?;
        pending.session.StartCapture()?;
        Ok(pending)
    }

    pub(super) fn read(self) -> Result<Vec<u8>> {
        let frame = self
            .arrived
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| {
                Error::new(
                    E_FAIL,
                    "No capture frame arrived. Check display access and retry",
                )
            })??;
        if frame.ContentSize()? != self.size {
            return Err(resized());
        }
        let surface = frame.Surface()?;
        let bitmap = SoftwareBitmap::CreateCopyFromSurfaceAsync(&surface)?.join()?;
        if bitmap.PixelWidth()? != self.size.Width || bitmap.PixelHeight()? != self.size.Height {
            return Err(resized());
        }
        let count = (self.size.Width as u32)
            .checked_mul(self.size.Height as u32)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(resized)?;
        let buffer = Buffer::Create(count)?;
        bitmap.CopyToBuffer(&buffer)?;
        let mut pixels = vec![0; count as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut pixels)?;
        Ok(pixels)
    }
}

fn resized() -> Error {
    Error::new(E_FAIL, "Frame does not match the display. Retry capture")
}
