//! BSML helpers that are C++ functions rather than il2cpp methods.

use std::ffi::c_void;

use crate::{Object, ffi};

/// `BSML::parse_and_construct`. `id` and event attributes bind to `host`'s
/// fields and methods by name.
pub fn parse(text: &str, parent: Object, host: Object) -> bool {
    unsafe { ffi::sc_bsml_parse(text.as_ptr(), text.len(), parent, host) }
}

/// `BSML::Utilities::LoadSpriteRaw`.
pub fn sprite_load_raw(bytes: &[u8]) -> Object {
    unsafe { ffi::sc_sprite_load_raw(bytes.as_ptr(), bytes.len()) }
}

/// `BSML::Lite::ArrayToSprite`.
pub fn sprite_from_array(bytes: &[u8]) -> Object {
    unsafe { ffi::sc_sprite_from_array(bytes.as_ptr(), bytes.len()) }
}

/// `BSML::Lite::CreateText`, in italics, under the `RectTransform` `parent`.
pub fn create_text(parent: Object, text: &str, font_size: f32, position: (f32, f32)) -> Object {
    unsafe { ffi::sc_text_create(parent, text.as_ptr(), text.len(), font_size, position.0, position.1) }
}

/// A `BSML::Gradient`. Parsed gradients are never freed.
#[derive(Clone, Copy)]
pub struct Gradient(*mut c_void);

// BSML gradients are immutable once parsed.
unsafe impl Send for Gradient {}
unsafe impl Sync for Gradient {}

impl Gradient {
    pub fn parse(text: &str) -> Self {
        Self(unsafe { ffi::sc_gradient_parse(text.as_ptr(), text.len()) })
    }

    /// A `UnityEngine.Color32` as `[r, g, b, a]`.
    pub fn sample(self, time: f32) -> [u8; 4] {
        let mut color = [0u8; 4];
        unsafe { ffi::sc_gradient_sample(self.0, time, color.as_mut_ptr()) };
        color
    }
}

/// `BSML::Utilities::ParseHTMLColorOpt`, as `[r, g, b, a]`.
pub fn parse_html_color(text: &str) -> Option<[f32; 4]> {
    let mut color = [0f32; 4];
    unsafe { ffi::sc_parse_html_color(text.as_ptr(), text.len(), color.as_mut_ptr()) }.then_some(color)
}

extern "C" fn call(context: *mut c_void) {
    // SAFETY: `set_on_hide` passes a `fn()` as the context.
    let function: fn() = unsafe { std::mem::transmute(context) };
    function();
}

/// Sets or clears `BSML::ModalView::onHide`.
pub fn set_on_hide(modal: Object, function: Option<fn()>) {
    unsafe {
        match function {
            Some(function) => ffi::sc_modal_set_on_hide(modal, Some(call), function as *mut c_void),
            None => ffi::sc_modal_set_on_hide(modal, None, std::ptr::null_mut()),
        }
    }
}

/// `BSML::ButtonIconImage::SetIcon`.
pub fn set_button_icon(button_icon_image: Object, sprite: Object) {
    unsafe { ffi::sc_button_icon_set(button_icon_image, sprite) }
}
