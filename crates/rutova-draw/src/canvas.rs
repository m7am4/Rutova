//! One Direct2D target on Windows' software renderer (WARP); no swapchain, graphics card, GPU loop or runtime dependency.

use crate::Rect;
use rutova_win::imaging::Still;
use std::collections::HashMap;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DeviceContext, ID2D1Factory1, ID2D1GradientStopCollection,
    ID2D1RenderTarget, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES,
    D2D1_BITMAP_PROPERTIES1, D2D1_BRUSH_PROPERTIES, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NO_SNAP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_RENDER_TARGET, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::Graphics::Gdi::{
    SetDIBitsToDevice, BITMAPINFO, BI_RGB, DIB_RGB_COLORS, HDC,
};
use windows_numerics::{Matrix3x2, Vector2};

/// Small text is hard to read on laptop screens, so it grows more than headings do.
fn readable_size(size: f32) -> f32 {
    if size < 13.0 {
        size + 1.5
    } else {
        size * 1.08
    }
}

const STRIP: u32 = 128;

/// The picture everything is drawn into.
struct Sheet {
    context: ID3D11DeviceContext,
    picture: ID3D11Texture2D,
    strip: ID3D11Texture2D,
    size: (u32, u32),
}

impl Sheet {
    fn new(
        device: &ID3D11Device,
        target: &ID2D1DeviceContext,
        size: (u32, u32),
        see_through: bool,
    ) -> windows::core::Result<Self> {
        let mut look = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let texture = |look: &D3D11_TEXTURE2D_DESC| {
            let mut texture = None;
            unsafe { device.CreateTexture2D(look, None, Some(&mut texture)) }?;
            texture.ok_or_else(windows::core::Error::empty)
        };
        let picture = texture(&look)?;
        look.Height = STRIP;
        look.Usage = D3D11_USAGE_STAGING;
        look.BindFlags = 0;
        look.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let strip = texture(&look)?;
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: if see_through { D2D1_ALPHA_MODE_PREMULTIPLIED } else { D2D1_ALPHA_MODE_IGNORE },
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        unsafe {
            let surface: IDXGISurface = picture.cast()?;
            let bitmap = target.CreateBitmapFromDxgiSurface(&surface, Some(&properties))?;
            target.SetTarget(&bitmap);
            let context = device.GetImmediateContext()?;
            Ok(Self { context, picture, strip, size })
        }
    }

    /// All of the picture, four bytes a pixel, blue first.
    fn read(&self) -> windows::core::Result<Vec<u8>> {
        let row = self.size.0 as usize * 4;
        let mut pixels = Vec::with_capacity(row * self.size.1 as usize);
        let mut top = 0;
        while top < self.size.1 {
            let rows = STRIP.min(self.size.1 - top);
            let part = D3D11_BOX { left: 0, top, front: 0, right: self.size.0, bottom: top + rows, back: 1 };
            let mut data = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe {
                self.context
                    .CopySubresourceRegion(&self.strip, 0, 0, 0, 0, &self.picture, 0, Some(&part));
                self.context.Map(&self.strip, 0, D3D11_MAP_READ, 0, Some(&mut data))?;
                for y in 0..rows as usize {
                    let start = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
                    pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
                }
                self.context.Unmap(&self.strip, 0);
            }
            top += rows;
        }
        Ok(pixels)
    }

    /// Copies `area` of the picture to the same place on `dc`.
    fn show(&self, dc: HDC, area: RECT) -> windows::core::Result<()> {
        let (left, right) = (area.left.max(0) as u32, (area.right.max(0) as u32).min(self.size.0));
        let (mut top, bottom) = (area.top.max(0) as u32, (area.bottom.max(0) as u32).min(self.size.1));
        while top < bottom && left < right {
            let rows = STRIP.min(bottom - top);
            let part = D3D11_BOX { left, top, front: 0, right, bottom: top + rows, back: 1 };
            let mut data = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe {
                self.context
                    .CopySubresourceRegion(&self.strip, 0, 0, 0, 0, &self.picture, 0, Some(&part));
                self.context.Map(&self.strip, 0, D3D11_MAP_READ, 0, Some(&mut data))?;
                let mut info = BITMAPINFO::default();
                info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
                info.bmiHeader.biWidth = (data.RowPitch / 4) as i32;
                info.bmiHeader.biHeight = -(rows as i32);
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                info.bmiHeader.biCompression = BI_RGB.0;
                SetDIBitsToDevice(
                    dc,
                    left as i32,
                    top as i32,
                    right - left,
                    rows,
                    0,
                    0,
                    0,
                    rows,
                    data.pData,
                    &info,
                    DIB_RGB_COLORS,
                );
                self.context.Unmap(&self.strip, 0);
            }
            top += rows;
        }
        Ok(())
    }
}

pub struct Canvas {
    factory: Option<ID2D1Factory1>,
    text: Option<IDWriteFactory>,
    device: Option<(ID3D11Device, ID2D1DeviceContext)>,
    target: Option<ID2D1RenderTarget>,
    sheet: Option<Sheet>,
    brush: Option<ID2D1SolidColorBrush>,
    formats: HashMap<(i32, bool, bool), IDWriteTextFormat>,
    symbols: HashMap<i32, IDWriteTextFormat>,
    stops: HashMap<[(u32, u16); 3], ID2D1GradientStopCollection>,
    images: HashMap<u64, ID2D1Bitmap>,
    kept: Option<ID2D1Bitmap>,
    scale: f32,
    window_scale: f32,
    origin: (f32, f32),
    gliding: bool,
    see_through: bool,
    pub failures: u32,
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            factory: None,
            text: None,
            device: None,
            target: None,
            sheet: None,
            brush: None,
            formats: HashMap::new(),
            symbols: HashMap::new(),
            stops: HashMap::new(),
            images: HashMap::new(),
            kept: None,
            scale: 1.0,
            window_scale: 1.0,
            origin: (0.0, 0.0),
            gliding: false,
            see_through: false,
            failures: 0,
        }
    }

    /// Draws on nothing instead of black, so that glass shows where nothing is drawn.
    pub fn see_through(&mut self, on: bool) {
        if self.see_through != on {
            self.see_through = on;
            self.release_render_target();
        }
    }

    /// Everything that was drawn, four bytes a pixel, blue first.
    pub fn pixels(&self) -> Option<Vec<u8>> {
        self.sheet.as_ref()?.read().ok()
    }

    fn cached_stops(
        &mut self,
        s0: (u32, f32),
        s1: (u32, f32),
        s2: Option<(u32, f32)>,
    ) -> Option<ID2D1GradientStopCollection> {
        let q = |a: f32| (a.clamp(0.0, 1.0) * 1000.0).round() as u16;
        let key = [
            (s0.0, q(s0.1)),
            (s1.0, q(s1.1)),
            s2.map_or((u32::MAX, 0), |v| (v.0, q(v.1))),
        ];
        if let Some(existing) = self.stops.get(&key) {
            return Some(existing.clone());
        }
        let target = self.target.as_ref()?;
        let collection = if let Some(s2) = s2 {
            let arr = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: self.rgba(s0.0, s0.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: self.rgba(s1.0, s1.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: self.rgba(s2.0, s2.1),
                },
            ];
            unsafe {
                target.CreateGradientStopCollection(&arr, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            }
            .ok()?
        } else {
            let arr = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: self.rgba(s0.0, s0.1),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: self.rgba(s1.0, s1.1),
                },
            ];
            unsafe {
                target.CreateGradientStopCollection(&arr, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            }
            .ok()?
        };
        if self.stops.len() < 128 {
            self.stops.insert(key, collection.clone());
        }
        Some(collection)
    }

    fn color(&self, rgb: u32) -> D2D1_COLOR_F {
        self.rgba(rgb, 1.0)
    }

    fn rgba(&self, rgb: u32, alpha: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
            g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
            b: (rgb & 0xFF) as f32 / 255.0,
            a: alpha.clamp(0.0, 1.0),
        }
    }

    /// Direct2D on a software device of its own.
    fn open(factory: &ID2D1Factory1) -> windows::core::Result<(ID3D11Device, ID2D1DeviceContext)> {
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
            let target = factory
                .CreateDevice(&device.cast::<IDXGIDevice>()?)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            Ok((device, target))
        }
    }

    /// Starts drawing `bounds` of a window of this size.
    pub fn begin(&mut self, window: (i32, i32), bounds: RECT, dpi: u32) -> bool {
        if window.0 <= 0 || window.1 <= 0 || bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return false;
        }
        if self.factory.is_none() {
            match unsafe {
                D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            } {
                Ok(factory) => self.factory = Some(factory),
                Err(_) => return false,
            }
        }
        if !self.open_text() {
            return false;
        }
        if self.target.is_none() {
            let Some(factory) = &self.factory else {
                return false;
            };
            match Self::open(factory) {
                Ok((device, context)) => {
                    self.target = context.cast().ok();
                    self.device = Some((device, context));
                }
                Err(_) => {
                    self.failures += 1;
                    return false;
                }
            }
        }
        let size = (window.0 as u32, window.1 as u32);
        if self.sheet.as_ref().is_none_or(|sheet| sheet.size != size) {
            let Some((device, target)) = &self.device else {
                return false;
            };
            unsafe { target.SetTarget(None) };
            self.sheet = None;
            match Sheet::new(device, target, size, self.see_through) {
                Ok(sheet) => self.sheet = Some(sheet),
                Err(_) => {
                    self.failures += 1;
                    self.release_render_target();
                    return false;
                }
            }
        }
        if self.brush.is_none() {
            let Some(target) = &self.target else {
                return false;
            };
            match unsafe {
                target.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    },
                    None,
                )
            } {
                Ok(brush) => self.brush = Some(brush),
                Err(_) => {
                    self.release_render_target();
                    self.failures += 1;
                    return false;
                }
            }
        }
        let Some(target) = &self.target else {
            return false;
        };
        self.scale = dpi as f32 / 96.0;
        self.window_scale = self.scale;
        self.gliding = false;
        unsafe {
            target.SetTextAntialiasMode(if self.see_through {
                D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE
            } else {
                D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE
            });
            target.BeginDraw();
        }
        self.offset(0.0, 0.0);
        self.set_color(0);
        if let (Some(target), Some(brush)) = (&self.target, &self.brush) {
            let rect = D2D_RECT_F {
                left: bounds.left as f32 / self.scale,
                top: bounds.top as f32 / self.scale,
                right: bounds.right as f32 / self.scale,
                bottom: bounds.bottom as f32 / self.scale,
            };
            unsafe {
                if self.see_through {
                    target.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    target.Clear(Some(&D2D1_COLOR_F::default()));
                    target.PopAxisAlignedClip();
                } else {
                    target.FillRectangle(&rect, brush);
                }
            }
        }
        true
    }

    pub fn end(&mut self) -> bool {
        let Some(target) = &self.target else {
            return true;
        };
        if unsafe { target.EndDraw(None, None) }.is_err() {
            self.failures += 1;
            self.release_render_target();
            return false;
        }
        true
    }

    /// Copies what was drawn to the same place on `dc`.
    pub fn show(&mut self, dc: HDC, area: RECT) -> bool {
        let shown = self.sheet.as_ref().is_some_and(|sheet| sheet.show(dc, area).is_ok());
        if !shown {
            self.failures += 1;
            self.release_render_target();
        }
        shown
    }

    pub fn offset(&mut self, x: f32, y: f32) {
        self.origin = (x, y);
        let Some(target) = &self.target else {
            return;
        };
        let transform = Matrix3x2 {
            M11: self.scale,
            M22: self.scale,
            M31: x * self.scale,
            M32: y * self.scale,
            ..Default::default()
        };
        unsafe { target.SetTransform(&transform) };
    }

    /// Looks at the page from closer by:
    pub fn look(&mut self, zoom: f32, x: f32, y: f32, moving: bool) {
        self.scale = self.window_scale * zoom;
        self.gliding = moving;
        self.offset(-x, -y);
    }

    /// Back to the plain window.
    pub fn look_away(&mut self) {
        self.look(1.0, 0.0, 0.0, false);
    }

    /// The rectangle with its edges on whole screen pixels, so fills and outlines meet exactly.
    pub fn snapped(&self, rect: Rect) -> Rect {
        if self.gliding {
            return rect;
        }
        let edge = |value: f32, origin: f32| {
            ((value + origin) * self.scale).round() / self.scale - origin
        };
        let (x, y) = (edge(rect.x, self.origin.0), edge(rect.y, self.origin.1));
        let least = 1.0 / self.scale;
        Rect::new(
            x,
            y,
            (edge(rect.right(), self.origin.0) - x).max(least.min(rect.w)),
            (edge(rect.bottom(), self.origin.1) - y).max(least.min(rect.h)),
        )
    }

    /// Line width in whole screen pixels, at least one.
    fn whole_width(&self, width: f32) -> f32 {
        (width * self.scale).round().max(1.0) / self.scale
    }

    /// Outline that lies inside the rectangle and follows the same corners as its fill.
    fn outline(&self, rect: Rect, width: f32, radius: f32) -> D2D1_ROUNDED_RECT {
        let rect = self.snapped(rect);
        let half = width / 2.0;
        let radius = (radius - half).max(0.0);
        D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x + half,
                top: rect.y + half,
                right: rect.right() - half,
                bottom: rect.bottom() - half,
            },
            radiusX: radius,
            radiusY: radius,
        }
    }

    /// Limits drawing to the part of the window that has to be drawn again.
    pub fn clip_pixels(&mut self, area: RECT) {
        self.clip(Rect::new(
            area.left as f32 / self.scale,
            area.top as f32 / self.scale,
            (area.right - area.left) as f32 / self.scale,
            (area.bottom - area.top) as f32 / self.scale,
        ));
    }

    fn set_color(&self, rgb: u32) {
        if let Some(brush) = &self.brush {
            unsafe { brush.SetColor(&self.color(rgb)) };
        }
    }

    fn set_rgba(&self, rgb: u32, alpha: f32) {
        if let Some(brush) = &self.brush {
            unsafe { brush.SetColor(&self.rgba(rgb, alpha)) };
        }
    }

    pub fn fill(&mut self, rect: Rect, rgb: u32, radius: f32) {
        let rect = self.snapped(rect);
        let Some(target) = &self.target else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_color(rgb);
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.FillRoundedRectangle(&rounded, brush);
        }
    }

    pub fn fill_rgba(&mut self, rect: Rect, rgb: u32, alpha: f32, radius: f32) {
        let rect = self.snapped(rect);
        let Some(target) = &self.target else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_rgba(rgb, alpha);
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.FillRoundedRectangle(&rounded, brush);
        }
    }

    /// Diagonal gradient from the top left to the bottom right corner.
    pub fn fill_linear(
        &mut self,
        rect: Rect,
        radius: f32,
        top_left: (u32, f32),
        bottom_right: (u32, f32),
    ) {
        self.gradient(rect, radius, top_left, bottom_right, rect.right());
    }

    /// Gradient from the top edge to the bottom edge.
    pub fn fill_vertical(&mut self, rect: Rect, top: (u32, f32), bottom: (u32, f32)) {
        self.gradient(rect, 0.0, top, bottom, rect.x);
    }

    fn gradient(
        &mut self,
        rect: Rect,
        radius: f32,
        top_left: (u32, f32),
        bottom_right: (u32, f32),
        end_x: f32,
    ) {
        let rect = self.snapped(rect);
        let Some(collection) = self.cached_stops(top_left, bottom_right, None) else {
            self.fill_rgba(rect, top_left.0, top_left.1, radius);
            return;
        };
        let Some(target) = &self.target else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 {
                X: rect.x,
                Y: rect.y,
            },
            endPoint: Vector2 {
                X: end_x,
                Y: rect.bottom(),
            },
        };
        let Ok(brush) = (unsafe { target.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            self.fill_rgba(rect, top_left.0, top_left.1, radius);
            return;
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            target.FillRoundedRectangle(&rounded, &brush);
        }
    }

    pub fn border(&mut self, rect: Rect, rgb: u32, width: f32, radius: f32) {
        let Some(target) = &self.target else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_color(rgb);
        let width = self.whole_width(width);
        let rounded = self.outline(rect, width, radius);
        unsafe {
            target.DrawRoundedRectangle(
                &rounded,
                brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    pub fn border_sunlit(
        &mut self,
        rect: Rect,
        radius: f32,
        width: f32,
        top_left: (u32, f32),
        mid: (u32, f32),
        bottom_right: (u32, f32),
    ) {
        self.border_fade(rect, radius, width, [top_left, mid, bottom_right], rect.right());
    }

    /// Outline that fades from the top edge to the bottom edge.
    pub fn border_down(
        &mut self,
        rect: Rect,
        radius: f32,
        width: f32,
        top: (u32, f32),
        mid: (u32, f32),
        bottom: (u32, f32),
    ) {
        self.border_fade(rect, radius, width, [top, mid, bottom], rect.x);
    }

    fn border_fade(
        &mut self,
        rect: Rect,
        radius: f32,
        width: f32,
        [top_left, mid, bottom_right]: [(u32, f32); 3],
        end_x: f32,
    ) {
        let Some(collection) = self.cached_stops(top_left, mid, Some(bottom_right)) else {
            self.border(rect, mid.0, width, radius);
            return;
        };
        let Some(target) = &self.target else {
            return;
        };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 {
                X: rect.x,
                Y: rect.y,
            },
            endPoint: Vector2 {
                X: end_x,
                Y: rect.bottom(),
            },
        };
        let Ok(brush) = (unsafe { target.CreateLinearGradientBrush(&props, None, &collection) })
        else {
            self.border(rect, mid.0, width, radius);
            return;
        };
        let width = self.whole_width(width);
        let rounded = self.outline(rect, width, radius);
        unsafe {
            target.DrawRoundedRectangle(
                &rounded,
                &brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_radial_light(
        &mut self,
        bounds: Rect,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        center: (u32, f32),
        mid: (u32, f32),
        edge: (u32, f32),
    ) {
        let Some(collection) = self.cached_stops(center, mid, Some(edge)) else {
            return;
        };
        let Some(target) = &self.target else {
            return;
        };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { X: cx, Y: cy },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: rx,
            radiusY: ry,
        };
        let Ok(brush) = (unsafe { target.CreateRadialGradientBrush(&props, None, &collection) })
        else {
            return;
        };
        let rect = D2D_RECT_F {
            left: bounds.x,
            top: bounds.y,
            right: bounds.right(),
            bottom: bounds.bottom(),
        };
        unsafe {
            target.FillRectangle(&rect, &brush);
        }
    }

    fn open_text(&mut self) -> bool {
        if self.text.is_none() {
            self.text = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok();
        }
        self.text.is_some()
    }

    fn format(&mut self, size: f32, bold: bool, single_line: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as i32, bold, single_line);
        if !self.formats.contains_key(&key) {
            let text = self.text.as_ref()?;
            let mut format: Option<IDWriteTextFormat> = None;
            for family in [
                if size >= 19.0 {
                    "Segoe UI Variable Display"
                } else {
                    "Segoe UI Variable Text"
                },
                "Segoe UI",
            ] {
                let wide = rutova_win::strings::to_wide(family);
                let locale = rutova_win::strings::to_wide("en-us");
                if let Ok(created) = unsafe {
                    text.CreateTextFormat(
                        PCWSTR(wide.as_ptr()),
                        None,
                        if bold {
                            DWRITE_FONT_WEIGHT_SEMI_BOLD
                        } else {
                            DWRITE_FONT_WEIGHT_NORMAL
                        },
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        PCWSTR(locale.as_ptr()),
                    )
                } {
                    format = Some(created);
                    break;
                }
            }
            let format = format?;
            unsafe {
                let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = format.SetWordWrapping(if single_line {
                    DWRITE_WORD_WRAPPING_NO_WRAP
                } else {
                    DWRITE_WORD_WRAPPING_WRAP
                });
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(sign) = text.CreateEllipsisTrimmingSign(&format) {
                    let _ = format.SetTrimming(&trimming, &sign);
                }
            }
            self.formats.insert(key, format);
        }
        self.formats.get(&key).cloned()
    }

    /// One line of text, measured the way `label` draws it.
    fn measured(&mut self, value: &str, size: f32, bold: bool) -> Option<IDWriteTextLayout> {
        if !self.open_text() {
            return None;
        }
        let format = self.format(readable_size(size), bold, true)?;
        unsafe {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        let wide: Vec<u16> = value.encode_utf16().collect();
        unsafe { self.text.as_ref()?.CreateTextLayout(&wide, &format, 1e6, 100.0) }.ok()
    }

    /// One of Windows' own symbols, in the middle of `rect`.
    pub fn symbol(&mut self, sign: char, rect: Rect, size: f32, rgb: u32) {
        let key = (size * 10.0) as i32;
        if !self.symbols.contains_key(&key) {
            let Some(text) = &self.text else {
                return;
            };
            let mut fonts = None;
            let _ = unsafe { text.GetSystemFontCollection(&mut fonts, false) };
            let known = |family: &str| {
                let wide = rutova_win::strings::to_wide(family);
                let (mut index, mut found) = Default::default();
                fonts.as_ref().is_some_and(|fonts| {
                    unsafe { fonts.FindFamilyName(PCWSTR(wide.as_ptr()), &mut index, &mut found) }.is_ok()
                        && found.as_bool()
                })
            };
            let family = if known("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            let (family, locale) =
                (rutova_win::strings::to_wide(family), rutova_win::strings::to_wide("en-us"));
            let made = unsafe {
                text.CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
            };
            let Ok(format) = made else {
                return;
            };
            unsafe {
                let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }
            self.symbols.insert(key, format);
        }
        self.set_color(rgb);
        let (Some(target), Some(format), Some(brush)) = (&self.target, self.symbols.get(&key), &self.brush) else {
            return;
        };
        let place = D2D_RECT_F { left: rect.x, top: rect.y, right: rect.right(), bottom: rect.bottom() };
        let letter = [sign as u32 as u16];
        unsafe {
            target.DrawText(
                &letter,
                format,
                &place,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn text_width(&mut self, value: &str, size: f32, bold: bool) -> f32 {
        let mut look = DWRITE_TEXT_METRICS::default();
        match self.measured(value, size, bold) {
            Some(text) if unsafe { text.GetMetrics(&mut look) }.is_ok() => look.widthIncludingTrailingWhitespace,
            _ => 0.0,
        }
    }

    /// How far from the start of the text a caret in front of byte `at` stands.
    pub fn caret_x(&mut self, value: &str, size: f32, bold: bool, at: usize) -> f32 {
        let at = value.get(..at).map_or(0, |start| start.encode_utf16().count()) as u32;
        let (mut x, mut y, mut spot) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        match self.measured(value, size, bold) {
            Some(text) if unsafe { text.HitTestTextPosition(at, false, &mut x, &mut y, &mut spot) }.is_ok() => x,
            _ => 0.0,
        }
    }

    /// The byte of the text that a click `x` from its start stands in front of.
    pub fn caret_at(&mut self, value: &str, size: f32, bold: bool, x: f32) -> usize {
        let (mut behind, mut inside) = Default::default();
        let mut spot = DWRITE_HIT_TEST_METRICS::default();
        let Some(text) = self.measured(value, size, bold) else {
            return 0;
        };
        if unsafe { text.HitTestPoint(x, 1.0, &mut behind, &mut inside, &mut spot) }.is_err() {
            return 0;
        }
        let place = spot.textPosition + if behind.as_bool() { spot.length } else { 0 };
        let mut units = 0;
        for (at, letter) in value.char_indices() {
            if units >= place {
                return at;
            }
            units += letter.len_utf16() as u32;
        }
        value.len()
    }

    pub fn label(
        &mut self,
        value: &str,
        rect: Rect,
        size: f32,
        rgb: u32,
        bold: bool,
        center: bool,
    ) {
        if value.is_empty() {
            return;
        }
        let Some(target) = self.target.clone() else {
            return;
        };
        let single_line = rect.h < size * 1.85 && !value.contains('\n') && !value.contains('\r');
        let size = readable_size(size);
        let slack = ((size * 1.45 - rect.h) / 2.0).max(0.0);
        let rect = Rect::new(rect.x, rect.y - slack, rect.w, rect.h + 2.0 * slack);
        let Some(format) = self.format(size, bold, single_line) else {
            return;
        };
        unsafe {
            let _ = format.SetTextAlignment(if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
        }
        self.set_color(rgb);
        let Some(brush) = &self.brush else {
            return;
        };
        let wide: Vec<u16> = value.encode_utf16().collect();
        let layout = D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        let mut options = D2D1_DRAW_TEXT_OPTIONS_CLIP;
        if self.gliding {
            options |= D2D1_DRAW_TEXT_OPTIONS_NO_SNAP;
        }
        if self.see_through {
            options |= D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
        }
        unsafe {
            target.DrawText(
                &wide,
                &format,
                &layout,
                brush,
                options,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// A text of many lines from the top of `rect`.
    pub fn paragraph(&mut self, value: &str, rect: Rect, size: f32, rgb: u32) {
        let first = value.chars().find(|c| c.is_alphabetic());
        let from_right = first.is_some_and(|c| matches!(c, '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FEFC}'));
        if !self.open_text() {
            return;
        }
        let size = readable_size(size);
        let Some(format) = self.format(size, false, false) else {
            return;
        };
        let wide: Vec<u16> = value.encode_utf16().collect();
        self.set_color(rgb);
        let (Some(text), Some(target), Some(brush)) = (&self.text, &self.target, &self.brush) else {
            return;
        };
        unsafe {
            let Ok(layout) = text.CreateTextLayout(&wide, &format, rect.w, rect.h) else {
                return;
            };
            let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * 1.42, size * 1.12);
            if from_right {
                let _ = layout.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
            }
            let start = windows_numerics::Vector2 { X: rect.x, Y: rect.y };
            target.DrawTextLayout(start, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: u32, width: f32) {
        let (mut x1, mut y1, mut x2, mut y2, mut width) = (x1, y1, x2, y2, width);
        if !self.gliding && width <= 2.0 && (x1 == x2 || y1 == y2) {
            width = self.whole_width(width);
            let centre = |value: f32, origin: f32| {
                let start = ((value + origin - width / 2.0) * self.scale).round() / self.scale;
                start - origin + width / 2.0
            };
            if y1 == y2 {
                y1 = centre(y1, self.origin.1);
                y2 = y1;
            } else {
                x1 = centre(x1, self.origin.0);
                x2 = x1;
            }
        }
        let Some(target) = &self.target else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_color(rgb);
        unsafe {
            target.DrawLine(
                windows_numerics::Vector2 { X: x1, Y: y1 },
                windows_numerics::Vector2 { X: x2, Y: y2 },
                brush,
                width,
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    pub fn dot(&mut self, x: f32, y: f32, radius: f32, rgb: u32) {
        let Some(target) = &self.target else {
            return;
        };
        let Some(brush) = &self.brush else {
            return;
        };
        self.set_color(rgb);
        let ellipse = D2D1_ELLIPSE {
            point: windows_numerics::Vector2 { X: x, Y: y },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { target.FillEllipse(&ellipse, brush) };
    }

    pub fn clip(&mut self, rect: Rect) {
        let Some(target) = &self.target else {
            return;
        };
        let clip = D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        };
        unsafe {
            target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn unclip(&mut self) {
        if let Some(target) = &self.target {
            unsafe {
                target.PopAxisAlignedClip();
            }
        }
    }

    pub fn image(&mut self, still: &Still, destination: Rect, fill: bool, stretch: bool) {
        let mode = if stretch {
            "stretch"
        } else if fill {
            "fill"
        } else {
            "fit"
        };
        self.image_fit(still, destination, mode);
    }

    /// The still as a bitmap on the current target, uploaded once and then reused.
    fn bitmap(&mut self, still: &Still) -> Option<ID2D1Bitmap> {
        if still.width == 0 || still.height == 0 {
            return None;
        }
        let target = self.target.clone()?;
        if let std::collections::hash_map::Entry::Vacant(e) = self.images.entry(still.id) {
            let properties = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: if still.premultiplied {
                        D2D1_ALPHA_MODE_PREMULTIPLIED
                    } else {
                        D2D1_ALPHA_MODE_IGNORE
                    },
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U {
                width: still.width,
                height: still.height,
            };
            match unsafe {
                target.CreateBitmap(
                    size,
                    Some(still.pixels.as_ptr() as *const core::ffi::c_void),
                    still.width * 4,
                    &properties,
                )
            } {
                Ok(bitmap) => {
                    e.insert(bitmap);
                }
                Err(_) => return None,
            }
        }
        self.images.get(&still.id).cloned()
    }

    /// Fills a rounded rectangle with the picture, cropped to cover it.
    pub fn image_rounded(&mut self, still: &Still, rect: Rect, radius: f32) {
        let rect = self.snapped(rect);
        let (Some(bitmap), Some(target)) = (self.bitmap(still), self.target.clone()) else {
            return;
        };
        let (w, h) = (still.width as f32, still.height as f32);
        let scale = (rect.w / w).max(rect.h / h);
        let look = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: rect.x + (rect.w - w * scale) / 2.0,
                M32: rect.y + (rect.h - h * scale) / 2.0,
            },
        };
        let tile = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            if let Ok(brush) = target.CreateBitmapBrush(&bitmap, Some(&tile), Some(&look)) {
                target.FillRoundedRectangle(&rounded, &brush);
            }
        }
    }

    pub fn image_fit(&mut self, still: &Still, destination: Rect, fit: &str) {
        let (Some(bitmap), Some(target)) = (self.bitmap(still), self.target.clone()) else {
            return;
        };
        let source_w = still.width as f32;
        let source_h = still.height as f32;
        let mut draw = destination;
        if fit == "center" {
            let width = source_w;
            let height = source_h;
            draw = Rect::new(
                destination.x + (destination.w - width) / 2.0,
                destination.y + (destination.h - height) / 2.0,
                width,
                height,
            );
        } else if fit != "stretch" {
            let ratio = if fit == "fill" {
                (destination.w / source_w).max(destination.h / source_h)
            } else {
                (destination.w / source_w).min(destination.h / source_h)
            };
            let width = source_w * ratio;
            let height = source_h * ratio;
            draw = Rect::new(
                destination.x + (destination.w - width) / 2.0,
                destination.y + (destination.h - height) / 2.0,
                width,
                height,
            );
        }
        let destination_rect = D2D_RECT_F {
            left: draw.x,
            top: draw.y,
            right: draw.right(),
            bottom: draw.bottom(),
        };
        let source_rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: source_w,
            bottom: source_h,
        };
        self.clip(destination);
        unsafe {
            target.DrawBitmap(
                &bitmap,
                Some(&destination_rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                Some(&source_rect),
            );
        }
        self.unclip();
    }

    pub fn prune_images(&mut self, keep: impl Fn(u64) -> bool) {
        self.images.retain(|id, _| keep(*id));
    }

    pub fn remove_image(&mut self, id: u64) {
        self.images.remove(&id);
    }

    /// Remembers what the window shows now, to fade it out over what comes next.
    pub fn keep(&mut self) {
        self.kept = None;
        let (Some(target), Some(sheet)) = (&self.target, &self.sheet) else {
            return;
        };
        let look = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U { width: sheet.size.0, height: sheet.size.1 };
        self.kept = unsafe {
            target
                .CreateBitmap(size, None, 0, &look)
                .and_then(|copy| copy.CopyFromRenderTarget(None, target, None).map(|()| copy))
                .ok()
        };
    }

    /// Draws the remembered window above `bottom`, and forgets it once it cannot be seen.
    pub fn draw_kept(&mut self, bottom: f32, opacity: f32) {
        if opacity <= 0.0 {
            self.kept = None;
        }
        let (Some(kept), Some(target)) = (&self.kept, &self.target) else {
            return;
        };
        let size = unsafe { kept.GetPixelSize() };
        let bottom = (bottom * self.window_scale).round().min(size.height as f32);
        let part = D2D_RECT_F { left: 0.0, top: 0.0, right: size.width as f32, bottom };
        let plain = Matrix3x2 { M11: 1.0, M22: 1.0, ..Default::default() };
        unsafe {
            target.SetTransform(&plain);
            target.DrawBitmap(kept, Some(&part), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&part));
        }
        let (x, y) = self.origin;
        self.offset(x, y);
    }

    pub fn release_render_target(&mut self) {
        self.kept = None;
        self.images.clear();
        self.stops.clear();
        self.brush = None;
        self.sheet = None;
        self.target = None;
        self.device = None;
    }

    pub fn clear_images(&mut self) {
        self.images.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_sit_on_whole_pixels_at_every_size() {
        let mut canvas = Canvas::new();
        for scale in [1.0, 1.1, 1.25, 1.33, 1.5, 1.75, 2.0] {
            canvas.scale = scale;
            canvas.origin = (14.3, 60.7);
            let rect = Rect::new(10.4, 20.2, 101.3, 33.9);
            let whole = |value: f32| ((value * scale) - (value * scale).round()).abs() < 0.01;
            let fill = canvas.snapped(rect);
            assert!(whole(fill.x + 14.3) && whole(fill.right() + 14.3));
            assert!(whole(fill.y + 60.7) && whole(fill.bottom() + 60.7));
            let width = canvas.whole_width(1.0);
            assert!(whole(width) && width * scale >= 0.99);
            let line = canvas.outline(rect, width, 10.0);
            assert!((line.rect.left - width / 2.0 - fill.x).abs() < 0.01);
            assert!((line.rect.bottom + width / 2.0 - fill.bottom()).abs() < 0.01);
            assert!((line.radiusX + width / 2.0 - 10.0).abs() < 0.01);
        }
    }
    #[test]
    fn glass_stays_empty_where_nothing_is_drawn() {
        let whole = RECT { left: 0, top: 0, right: 40, bottom: 200 };
        for see_through in [true, false] {
            let mut canvas = Canvas::new();
            canvas.see_through(see_through);
            assert!(canvas.begin((40, 200), whole, 96));
            canvas.fill_rgba(Rect::new(0.0, 0.0, 20.0, 200.0), 0xFFFFFF, 0.5, 0.0);
            assert!(canvas.end());
            let pixels = canvas.pixels().unwrap();
            assert_eq!(pixels.len(), 40 * 200 * 4);
            let at = |x: usize, y: usize| &pixels[(y * 40 + x) * 4..][..4];
            if see_through {
                assert_eq!(at(30, 190), [0, 0, 0, 0]);
                assert!(at(10, 190).iter().all(|v| (127..=128).contains(v)));
            } else {
                assert_eq!(at(30, 190)[..3], [0, 0, 0]);
                assert!(at(10, 190)[..3].iter().all(|v| (127..=128).contains(v)));
            }
        }
    }

    #[test]
    fn the_last_window_fades_over_the_new_one() {
        let whole = RECT { left: 0, top: 0, right: 40, bottom: 40 };
        let mut canvas = Canvas::new();
        assert!(canvas.begin((40, 40), whole, 96));
        canvas.fill(Rect::new(0.0, 0.0, 40.0, 40.0), 0xFFFFFF, 0.0);
        assert!(canvas.end());
        canvas.keep();
        for (opacity, seen) in [(0.5, 127..=128), (0.0, 0..=0), (0.5, 0..=0)] {
            assert!(canvas.begin((40, 40), whole, 96));
            canvas.fill(Rect::new(0.0, 0.0, 40.0, 40.0), 0x000000, 0.0);
            canvas.draw_kept(20.0, opacity);
            assert!(canvas.end());
            let pixels = canvas.pixels().unwrap();
            assert!(seen.contains(&pixels[(10 * 40 + 10) * 4]), "{opacity}");
            assert_eq!(pixels[(30 * 40 + 10) * 4], 0);
        }
    }

    #[test]
    fn a_click_finds_the_place_of_the_caret() {
        let mut canvas = Canvas::new();
        for text in ["Visual", "é😀x", ""] {
            assert_eq!(canvas.caret_x(text, 20.0, false, 0), 0.0);
            for (at, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let x = canvas.caret_x(text, 20.0, false, at);
                assert_eq!(canvas.caret_at(text, 20.0, false, x + 0.1), at, "{text} {at}");
            }
            let end = canvas.caret_x(text, 20.0, false, text.len());
            assert!((canvas.text_width(text, 20.0, false) - end).abs() < 0.6);
        }
    }
}
