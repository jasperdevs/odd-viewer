use crate::gfx::Gfx;
use std::rc::Rc;
use windows::Win32::Foundation::HWND;

pub fn open(_owner: HWND, _g: Rc<Gfx>) {}
pub fn shoot(_what: &str) {}
pub fn tick() -> u32 {
    1000
}
