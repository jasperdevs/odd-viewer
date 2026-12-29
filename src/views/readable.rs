use crate::ui::Widget;
use windows::Win32::Foundation::*;

pub fn answer(_hwnd: HWND, _w: WPARAM, _l: LPARAM, _all: &[Widget]) -> Option<LRESULT> {
    None
}
