//! One Direct3D device for a presenter or the video reader.
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{E_POINTER, HMODULE},
        Graphics::{Direct3D::D3D_DRIVER_TYPE, Direct3D11::*},
    },
};

pub(super) fn open(driver: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: use the default adapter and request both interface outputs.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    device.zip(context).ok_or_else(|| Error::from(E_POINTER))
}
