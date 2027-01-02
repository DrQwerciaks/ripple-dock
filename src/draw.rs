//! A small drawing toolkit over Direct2D and DirectWrite. Lengths are the dock's units.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::UI::Composition::CompositionDrawingSurface;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_LAYER_PARAMETERS1,
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1Bitmap1,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, ID2D1DeviceContext, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::WinRT::Composition::ICompositionDrawingSurfaceInterop;
use windows::core::{HSTRING, Interface, Result};

use crate::device::RenderDevice;
use crate::look::Rgba;

/// x, y, width, height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

pub fn colour(c: Rgba) -> D2D1_COLOR_F {
    let f = |v: u8| v as f32 / 255.0;
    D2D1_COLOR_F { r: f(c.0), g: f(c.1), b: f(c.2), a: f(c.3) }
}

/// Text formats, made once.
pub struct Fonts {
    dwrite: IDWriteFactory,
    font: String,
    icons: &'static str,
    formats: RefCell<HashMap<(u32, bool, bool, bool), IDWriteTextFormat>>,
}

fn has(dwrite: &IDWriteFactory, family: &str) -> bool {
    let (mut all, mut at, mut there) = (None, 0, Default::default());
    unsafe {
        let _ = dwrite.GetSystemFontCollection(&mut all, false);
        all.is_some_and(|a| a.FindFamilyName(&HSTRING::from(family), &mut at, &mut there).is_ok()) && there.as_bool()
    }
}

impl Fonts {
    pub fn new(dwrite: &IDWriteFactory, font: &str) -> Fonts {
        // Windows 10 has only the older one; the glyphs used here have the same numbers in it.
        let icons = if has(dwrite, "Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
        Fonts { dwrite: dwrite.clone(), font: font.into(), icons, formats: RefCell::default() }
    }

    fn format(&self, size: f32, bold: bool, icon: bool, centre: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, bold, icon, centre);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Some(f.clone());
        }
        let family = if icon { self.icons } else { &self.font };
        unsafe {
            let weight = DWRITE_FONT_WEIGHT(if bold { 600 } else { 400 });
            let f = self.dwrite.CreateTextFormat(&HSTRING::from(family), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, &HSTRING::from("en")).ok()?;
            let _ = f.SetTextAlignment(if centre { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING });
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&f) {
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign);
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Some(f)
        }
    }

    pub fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        let Some(f) = self.format(size, bold, false, false) else { return 0.0 };
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.dwrite.CreateTextLayout(&wide, &f, 10_000.0, 100.0).and_then(|l| l.GetMetrics(&mut m)) }.map(|()| m.widthIncludingTrailingWhitespace).unwrap_or(0.0)
    }
}

pub struct Painter<'a> {
    ctx: ID2D1DeviceContext,
    fonts: &'a Fonts,
    brush: ID2D1SolidColorBrush,
}

/// Clears the surface and lets `f` draw on it.
pub fn draw_on(surface: &CompositionDrawingSurface, fonts: &Fonts, unit: f32, f: impl FnOnce(&mut Painter)) -> Result<()> {
    unsafe {
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut at = POINT::default();
        let ctx: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
        ctx.SetDpi(96.0, 96.0);
        ctx.SetTransform(&Matrix3x2 { m11: unit, m12: 0.0, m21: 0.0, m22: unit, m31: at.x as f32, m32: at.y as f32 });
        ctx.Clear(Some(&D2D1_COLOR_F::default()));
        let brush = ctx.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
        f(&mut Painter { ctx, fonts, brush });
        interop.EndDraw()
    }
}

impl Painter<'_> {
    fn set(&self, c: Rgba) {
        unsafe { self.brush.SetColor(&colour(c)) }
    }

    /// Draws what `f` does see-through, `alpha` of it.
    pub fn faded(&mut self, alpha: f32, f: impl FnOnce(&mut Self)) {
        if alpha >= 1.0 {
            return f(self);
        }
        if alpha <= 0.0 {
            return;
        }
        let how = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX },
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2 { m11: 1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: 0.0, m32: 0.0 },
            opacity: alpha,
            ..Default::default()
        };
        unsafe { self.ctx.PushLayer(&how, None) };
        f(self);
        unsafe { self.ctx.PopLayer() };
    }

    pub fn fill(&mut self, at: R, radius: f32, c: Rgba) {
        self.set(c);
        unsafe { self.ctx.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: at.d2d(), radiusX: radius, radiusY: radius }, &self.brush) }
    }

    /// A circle's outline around the middle of `at`.
    pub fn ring(&mut self, at: R, radius: f32, width: f32, c: Rgba) {
        self.set(c);
        let e = D2D1_ELLIPSE { point: Vector2 { x: at.x + at.w / 2.0, y: at.y + at.h / 2.0 }, radiusX: radius, radiusY: radius };
        unsafe { self.ctx.DrawEllipse(&e, &self.brush, width, None) }
    }

    /// An outline just inside `at`.
    pub fn edge(&mut self, at: R, radius: f32, width: f32, c: Rgba) {
        self.set(c);
        let i = width / 2.0;
        let rect = r(at.x + i, at.y + i, at.w - width, at.h - width).d2d();
        unsafe { self.ctx.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius - i, radiusY: radius - i }, &self.brush, width, None) }
    }

    /// Filled with colours that go over into each other, from the point `a` to `b`.
    pub fn sheen(&mut self, at: R, radius: f32, stops: &[(f32, Rgba)], a: (f32, f32), b: (f32, f32)) {
        let stops: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: colour(s.1) }).collect();
        let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { x: a.0, y: a.1 }, endPoint: Vector2 { x: b.0, y: b.1 } };
        unsafe {
            let plain: &ID2D1RenderTarget = &self.ctx;
            let brush = plain.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|s| plain.CreateLinearGradientBrush(&ends, None, &s));
            if let Ok(brush) = brush {
                self.ctx.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: at.d2d(), radiusX: radius, radiusY: radius }, &brush);
            }
        }
    }

    /// Only what is inside `at` shows.
    pub fn clip(&mut self, at: R, f: impl FnOnce(&mut Self)) {
        unsafe { self.ctx.PushAxisAlignedClip(&at.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        f(self);
        unsafe { self.ctx.PopAxisAlignedClip() };
    }

    /// Draws with `(x, y)` as the corner, `s` times as large.
    pub fn moved(&mut self, x: f32, y: f32, s: f32, f: impl FnOnce(&mut Self)) {
        let mut was = Matrix3x2::default();
        unsafe {
            self.ctx.GetTransform(&mut was);
            self.ctx.SetTransform(&Matrix3x2 { m11: was.m11 * s, m12: 0.0, m21: 0.0, m22: was.m22 * s, m31: was.m31 + x * was.m11, m32: was.m32 + y * was.m22 });
        }
        f(self);
        unsafe { self.ctx.SetTransform(&was) };
    }

    pub fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        self.fonts.width(s, size, bold)
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgba) {
        self.set(c);
        unsafe { self.ctx.DrawLine(Vector2 { x: a.0, y: a.1 }, Vector2 { x: b.0, y: b.1 }, &self.brush, width, None) }
    }

    fn string(&mut self, s: &str, at: R, f: Option<IDWriteTextFormat>, c: Rgba) {
        let Some(f) = f else { return };
        self.set(c);
        let options = D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
        unsafe { self.ctx.DrawText(&HSTRING::from(s), &f, &at.d2d(), &self.brush, options, DWRITE_MEASURING_MODE_NATURAL) }
    }

    pub fn text(&mut self, s: &str, at: R, size: f32, bold: bool, centre: bool, c: Rgba) {
        self.string(s, at, self.fonts.format(size, bold, false, centre), c);
    }

    /// A Segoe Fluent Icons glyph in the middle of `at`.
    pub fn icon(&mut self, glyph: char, at: R, size: f32, c: Rgba) {
        self.string(glyph.encode_utf8(&mut [0; 4]), at, self.fonts.format(size, false, true, true), c);
    }

    /// A picture that fills `at`, cut at its longer side.
    pub fn picture(&mut self, b: &ID2D1Bitmap1, at: R, radius: f32) {
        unsafe {
            let size = b.GetSize();
            let Ok(brush) = self.ctx.CreateBitmapBrush(b, None, None) else { return };
            let s = (at.w / size.width.max(1.0)).max(at.h / size.height.max(1.0));
            brush.SetTransform(&Matrix3x2 { m11: s, m12: 0.0, m21: 0.0, m22: s, m31: at.x + (at.w - size.width * s) / 2.0, m32: at.y + (at.h - size.height * s) / 2.0 });
            self.ctx.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: at.d2d(), radiusX: radius, radiusY: radius }, &brush);
        }
    }
}

/// A picture (PNG, JPEG) as premultiplied BGRA, no larger than `max` px: (width, height, pixels).
pub fn pixels(bytes: &[u8], max: u32) -> Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h)?;
        let s = (max as f32 / w.max(h).max(1) as f32).min(1.0);
        let (w, h) = (((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1));
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let to = wic.CreateFormatConverter()?;
        to.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut)?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        to.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok((w, h, px))
    }
}

/// Decodes a picture, no larger than `max` px.
pub fn picture(dev: &RenderDevice, bytes: &[u8], max: u32) -> Result<ID2D1Bitmap1> {
    let (w, h, px) = pixels(bytes, max)?;
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        dev.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr().cast()), w * 4, &props)
    }
}
