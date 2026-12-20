//! Direct3D 11 hanya ada di Windows; di OS lain renderer ini tidak tersedia (dipakai agar kode tetap bisa dikompilasi).
use crate::yuv::Pending;

pub struct D3d11;

pub fn probe() -> Option<(String, bool)> {
    None
}

#[allow(dead_code)]
impl D3d11 {
    pub fn new() -> Result<D3d11, String> {
        Err("Direct3D 11 hanya tersedia di Windows".into())
    }
    pub fn adapter(&self) -> &str {
        ""
    }
    pub fn fg_ok(&self) -> bool {
        false
    }
    pub fn push(&mut self, _p: &Pending, _fg: u32) -> Result<(), String> {
        Ok(())
    }
    pub fn render(&mut self, _w: u32, _h: u32, _aa: u32, _fg: u32) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
}
