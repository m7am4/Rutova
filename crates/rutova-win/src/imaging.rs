use crate::error::{hr, require};
use crate::fileio::FileFacts;
use rutova_core::output_topology::OutputMapping;
use rutova_core::poster::composed_poster_id;
use rutova_core::{Error, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::core::Interface;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, GUID_WICPixelFormat8bppIndexed, IWICBitmapDecoder, IWICBitmapFrameDecode, IWICBitmapSource,
    IWICFormatConverter, IWICImagingFactory, IWICMetadataQueryReader, WICBitmapCacheOnLoad,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapLockWrite,
    WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical, WICBitmapTransformOptions,
    WICBitmapTransformRotate0, WICBitmapTransformRotate180, WICBitmapTransformRotate270,
    WICBitmapTransformRotate90, WICDecodeMetadataCacheOnLoad, WICRect,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::{VT_I4, VT_UI1, VT_UI2, VT_UI4};
use windows::Win32::UI::Shell::SHCreateMemStream;

pub struct GifSummary {
    pub width: u32,
    pub height: u32,
    pub frame_count: u32,
    pub total_delay_ms: u32,
    pub still: Still,
}

pub struct ImagePreview {
    pub native_width: u32,
    pub native_height: u32,
    pub still: Still,
}

static PENDING_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Decoded BGRA still retained by the control app.
#[derive(Clone)]
pub struct Still {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub premultiplied: bool,
    pub pixels: Vec<u8>,
}

static STILL_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl Still {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self {
            id: STILL_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
            width,
            height,
            premultiplied: false,
            pixels,
        }
    }

    pub fn new_premultiplied(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self {
            id: STILL_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
            width,
            height,
            premultiplied: true,
            pixels,
        }
    }
}

pub fn factory() -> Result<IWICImagingFactory> {
    hr(
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) },
        "WIC",
    )
}

fn open_decoder(factory: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapDecoder> {
    let wide = crate::strings::to_wide(&path.to_string_lossy());
    hr(
        unsafe {
            factory.CreateDecoderFromFilename(
                windows::core::PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
        },
        "image decoder",
    )
}

fn decode_frame(factory: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapFrameDecode> {
    let decoder = open_decoder(factory, path)?;
    hr(unsafe { decoder.GetFrame(0) }, "image frame")
}

fn convert_source(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    format: &windows::core::GUID,
) -> Result<IWICFormatConverter> {
    let converter = hr(
        unsafe { factory.CreateFormatConverter() },
        "poster converter",
    )?;
    hr(
        unsafe {
            converter.Initialize(
                source,
                format,
                windows::Win32::Graphics::Imaging::WICBitmapDitherTypeNone,
                None,
                0.0,
                windows::Win32::Graphics::Imaging::WICBitmapPaletteTypeCustom,
            )
        },
        "poster pixels",
    )?;
    Ok(converter)
}

fn orient_frame(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
) -> Result<(IWICBitmapSource, u32, u32)> {
    let (width, height) = frame_size(frame)?;
    let base: IWICBitmapSource = frame
        .cast()
        .map_err(|error| Error::new(format!("image source HRESULT={}", error.code().0 as u32)))?;
    let orientation = unsafe { frame.GetMetadataQueryReader() }
        .ok()
        .and_then(|meta| {
            read_metadata_u32(&meta, "/app1/ifd/{ushort=274}")
                .or_else(|| read_metadata_u32(&meta, "/{ushort=274}"))
        })
        .unwrap_or(1);
    let transform = match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(
            WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(
            WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    };
    if transform == WICBitmapTransformRotate0 {
        return Ok((base, width, height));
    }
    let rotator = hr(
        unsafe { factory.CreateBitmapFlipRotator() },
        "orientation rotator",
    )?;
    if unsafe { rotator.Initialize(&base, transform) }.is_err() {
        return Ok((base, width, height));
    }
    let mut rw = 0u32;
    let mut rh = 0u32;
    if unsafe { rotator.GetSize(&mut rw, &mut rh) }.is_err() || rw == 0 || rh == 0 {
        return Ok((base, width, height));
    }
    let rotated: IWICBitmapSource = rotator
        .cast()
        .map_err(|error| Error::new(format!("rotator source HRESULT={}", error.code().0 as u32)))?;
    Ok((rotated, rw, rh))
}

fn convert(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
) -> Result<IWICFormatConverter> {
    convert_format(factory, frame, &GUID_WICPixelFormat32bppBGRA)
}

fn convert_format(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    format: &windows::core::GUID,
) -> Result<IWICFormatConverter> {
    let source: IWICBitmapSource = frame
        .cast()
        .map_err(|error| Error::new(format!("image source HRESULT={}", error.code().0 as u32)))?;
    convert_source(factory, &source, format)
}

fn frame_size(frame: &IWICBitmapFrameDecode) -> Result<(u32, u32)> {
    let mut width = 0u32;
    let mut height = 0u32;
    hr(
        unsafe { frame.GetSize(&mut width, &mut height) },
        "image size",
    )?;
    Ok((width, height))
}

pub fn validate_image(path: &Path) -> Result<()> {
    require(path.is_file(), "image file")?;
    let factory = factory()?;
    let frame = decode_frame(&factory, path)?;
    let (width, height) = frame_size(&frame)?;
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(Error::new("image dimensions"));
    }
    Ok(())
}

pub fn read_still(path: &Path, max_width: u32, max_height: u32) -> Result<Still> {
    Ok(read_image_metadata_and_preview(path, max_width, max_height)?.still)
}

/// The widest and the tallest screen that is on, or everything together for one picture across all.
pub fn screen_need(across_all: bool) -> (u32, u32) {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    unsafe extern "system" fn note(_: HMONITOR, _: HDC, area: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<RECT>)).push(*area) };
        BOOL(1)
    }
    let mut all: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(note), LPARAM(&mut all as *mut Vec<RECT> as isize));
    }
    let areas: Vec<[i32; 4]> = all.iter().map(|r| [r.left, r.top, r.right, r.bottom]).collect();
    need_of(&areas, across_all)
}

fn need_of(areas: &[[i32; 4]], across_all: bool) -> (u32, u32) {
    let side = |low: usize, high: usize| {
        let size = if across_all {
            let first = areas.iter().map(|a| a[low]).min().unwrap_or(0);
            areas.iter().map(|a| a[high]).max().unwrap_or(0) - first
        } else {
            areas.iter().map(|a| a[high] - a[low]).max().unwrap_or(0)
        };
        size.max(0) as u32
    };
    match (side(0, 2), side(1, 3)) {
        (0, _) | (_, 0) => (1920, 1080),
        found => found,
    }
}

/// The same picture made larger and clearer when it is smaller than the screen.
pub fn enhanced(still: Still, screen: (u32, u32)) -> Still {
    match rutova_core::enhance::enhance(&still.pixels, still.width, still.height, screen) {
        Some((pixels, width, height)) => Still { pixels, width, height, ..still },
        None => still,
    }
}

pub fn read_image_metadata_and_preview(
    path: &Path,
    max_width: u32,
    max_height: u32,
) -> Result<ImagePreview> {
    let factory = factory()?;
    let frame = decode_frame(&factory, path)?;
    let (oriented, width, height) = orient_frame(&factory, &frame)?;
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(Error::new("Cached still limits"));
    }
    let factor = 1.0f64.min(
        (f64::from(max_width) / f64::from(width)).min(f64::from(max_height) / f64::from(height)),
    );
    let scaled_width = ((f64::from(width) * factor) as u32).max(1);
    let scaled_height = ((f64::from(height) * factor) as u32).max(1);
    let source: IWICBitmapSource = if scaled_width != width || scaled_height != height {
        let scaled = (|| -> Result<IWICBitmapSource> {
            let scaler = hr(unsafe { factory.CreateBitmapScaler() }, "Still scaler")?;
            hr(
                unsafe {
                    scaler.Initialize(
                        &oriented,
                        scaled_width,
                        scaled_height,
                        WICBitmapInterpolationModeFant,
                    )
                },
                "Still scale",
            )?;
            let scaled_src: IWICBitmapSource = scaler.cast().map_err(|error| {
                Error::new(format!("Still scaler HRESULT={}", error.code().0 as u32))
            })?;
            let converter =
                convert_source(&factory, &scaled_src, &GUID_WICPixelFormat32bppBGRA)?;
            converter.cast().map_err(|error| {
                Error::new(format!("Still converter HRESULT={}", error.code().0 as u32))
            })
        })();
        match scaled {
            Ok(src) => src,
            Err(_) => {
                let converter =
                    convert_source(&factory, &oriented, &GUID_WICPixelFormat32bppBGRA)?;
                let scaler = hr(unsafe { factory.CreateBitmapScaler() }, "Still scaler")?;
                hr(
                    unsafe {
                        scaler.Initialize(
                            &converter,
                            scaled_width,
                            scaled_height,
                            WICBitmapInterpolationModeFant,
                        )
                    },
                    "Still scale",
                )?;
                scaler.cast().map_err(|error| {
                    Error::new(format!("Still scaler HRESULT={}", error.code().0 as u32))
                })?
            }
        }
    } else {
        let converter = convert_source(&factory, &oriented, &GUID_WICPixelFormat32bppBGRA)?;
        converter.cast().map_err(|error| {
            Error::new(format!("Still converter HRESULT={}", error.code().0 as u32))
        })?
    };
    let stride = scaled_width
        .checked_mul(4)
        .ok_or_else(|| Error::new("Still stride overflow"))?;
    let total_bytes = (stride as usize)
        .checked_mul(scaled_height as usize)
        .ok_or_else(|| Error::new("Still buffer overflow"))?;
    let mut pixels = vec![0u8; total_bytes];
    hr(
        unsafe { source.CopyPixels(std::ptr::null(), stride, &mut pixels) },
        "Still pixels",
    )?;
    Ok(ImagePreview {
        native_width: width,
        native_height: height,
        still: Still::new(scaled_width, scaled_height, pixels),
    })
}

pub fn load_branding_png(bytes: &[u8]) -> Result<Still> {
    let mut still = still_from_png(bytes, 128, 128)?;
    for pixel in still.pixels.chunks_exact_mut(4) {
        let alpha = pixel[3];
        let luma = (((u32::from(pixel[0]) * 29
            + u32::from(pixel[1]) * 150
            + u32::from(pixel[2]) * 77)
            >> 8) as u8)
            .min(alpha);
        pixel[0] = luma;
        pixel[1] = luma;
        pixel[2] = luma;
    }
    Ok(still)
}

/// A picture from memory, made smaller when it does not fit.
pub fn still_from_png(bytes: &[u8], most_width: u32, most_height: u32) -> Result<Still> {
    let stream =
        unsafe { SHCreateMemStream(Some(bytes)) }.ok_or_else(|| Error::new("Brand stream"))?;
    let factory = factory()?;
    let decoder = hr(
        unsafe {
            factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
        },
        "Brand PNG",
    )?;
    let frame = hr(unsafe { decoder.GetFrame(0) }, "Brand frame")?;
    let (width, height) = frame_size(&frame)?;
    if width == 0 || height == 0 || most_width == 0 || most_height == 0 {
        return Err(Error::new("Brand dimensions"));
    }
    let converter = convert_format(&factory, &frame, &GUID_WICPixelFormat32bppPBGRA)?;
    let mut source: IWICBitmapSource = converter
        .cast()
        .map_err(|error| Error::new(format!("Brand format HRESULT={}", error.code().0 as u32)))?;
    let mut scaled_width = width;
    let mut scaled_height = height;
    if width > most_width || height > most_height {
        let factor = (f64::from(most_width) / f64::from(width)).min(f64::from(most_height) / f64::from(height));
        scaled_width = ((f64::from(width) * factor).round() as u32).max(1);
        scaled_height = ((f64::from(height) * factor).round() as u32).max(1);
        let scaler = hr(unsafe { factory.CreateBitmapScaler() }, "Brand scaler")?;
        hr(
            unsafe {
                scaler.Initialize(
                    &converter,
                    scaled_width,
                    scaled_height,
                    WICBitmapInterpolationModeFant,
                )
            },
            "Brand scale",
        )?;
        source = scaler.cast().map_err(|error| {
            Error::new(format!("Brand scale HRESULT={}", error.code().0 as u32))
        })?;
    }
    let stride = scaled_width * 4;
    let mut pixels = vec![0u8; (stride * scaled_height) as usize];
    hr(
        unsafe { source.CopyPixels(std::ptr::null(), stride, &mut pixels) },
        "Brand copy",
    )?;
    Ok(Still::new_premultiplied(scaled_width, scaled_height, pixels))
}

fn png_intact(path: &Path) -> bool {
    use std::io::Read as _;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if meta.len() < 33 {
        return false;
    }
    let mut header = [0u8; 8];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    header == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
}

pub fn compose_output_poster(
    image: &Path,
    output: &OutputMapping,
    fit: &str,
    enhance: bool,
    directory: Option<&Path>,
) -> Result<PathBuf> {
    let width = output.bounds.right - output.bounds.left;
    let height = output.bounds.bottom - output.bounds.top;
    if width <= 0
        || height <= 0
        || u64::from(width as u32) * u64::from(height as u32) > 7680 * 4320
    {
        return Err(Error::new("beta poster pixel budget"));
    }
    let facts: FileFacts = crate::fileio::file_facts(image).unwrap_or_default();
    let image_text = image.to_string_lossy().to_string();
    let enhance = enhance && fit != "center";
    let mut id = composed_poster_id(&image_text, facts.size, facts.modified, width, height, fit);
    if id.is_empty() {
        return Err(Error::new("poster composition identity"));
    }
    if enhance {
        id.push('e');
    }
    let target_directory = match directory {
        Some(path) => path.to_path_buf(),
        None => crate::paths::poster_directory()?,
    };
    std::fs::create_dir_all(&target_directory)
        .map_err(|error| Error::new(format!("poster directory: {error}")))?;
    let path = target_directory.join(format!("beta-{id}.png"));
    if png_intact(&path) {
        return Ok(path);
    }
    let factory = factory()?;
    let frame = decode_frame(&factory, image)?;
    let (mut oriented, mut source_width, mut source_height) = orient_frame(&factory, &frame)?;
    let screen = (width as u32, height as u32);
    if enhance && rutova_core::enhance::target_size(source_width, source_height, screen).is_some() {
        let clear = enhanced(read_still(image, 16384, 16384)?, screen);
        let bitmap = hr(
            unsafe {
                factory.CreateBitmapFromMemory(
                    clear.width,
                    clear.height,
                    &GUID_WICPixelFormat32bppBGRA,
                    clear.width * 4,
                    &clear.pixels,
                )
            },
            "poster from enhanced photo",
        )?;
        (source_width, source_height) = (clear.width, clear.height);
        oriented = bitmap.cast().map_err(|_| Error::new("poster enhanced photo"))?;
    }
    if source_width == 0 || source_height == 0 || source_width > 16384 || source_height > 16384 {
        return Err(Error::new("poster source dimensions"));
    }
    let converter = convert_source(&factory, &oriented, &GUID_WICPixelFormat32bppBGRA)?;
    let mut source: IWICBitmapSource = converter.cast().map_err(|error| {
        Error::new(format!(
            "poster converter HRESULT={}",
            error.code().0 as u32
        ))
    })?;
    let mut scaled_width = width as u32;
    let mut scaled_height = height as u32;
    if fit == "fill" {
        let ratio = f64::from(width) / f64::from(height);
        let mut crop = WICRect {
            X: 0,
            Y: 0,
            Width: source_width as i32,
            Height: source_height as i32,
        };
        if f64::from(source_width) / f64::from(source_height) > ratio {
            crop.Width = ((f64::from(source_height) * ratio) as i32).clamp(1, source_width as i32);
            crop.X = (source_width as i32 - crop.Width) / 2;
        } else {
            crop.Height = ((f64::from(source_width) / ratio) as i32).clamp(1, source_height as i32);
            crop.Y = (source_height as i32 - crop.Height) / 2;
        }
        let clipper = hr(unsafe { factory.CreateBitmapClipper() }, "poster clipper")?;
        hr(
            unsafe { clipper.Initialize(&converter, &crop) },
            "poster crop",
        )?;
        source = clipper.cast().map_err(|error| {
            Error::new(format!("poster clipper HRESULT={}", error.code().0 as u32))
        })?;
    } else if fit == "fit" {
        let scale = f64::from(width) / f64::from(source_width);
        let scale = scale.min(f64::from(height) / f64::from(source_height));
        scaled_width = ((f64::from(source_width) * scale).floor() as u32).max(1);
        scaled_height = ((f64::from(source_height) * scale).floor() as u32).max(1);
    } else if fit == "center" {
        let crop_w = source_width.min(width as u32).max(1);
        let crop_h = source_height.min(height as u32).max(1);
        if crop_w < source_width || crop_h < source_height {
            let crop = WICRect {
                X: ((source_width - crop_w) / 2) as i32,
                Y: ((source_height - crop_h) / 2) as i32,
                Width: crop_w as i32,
                Height: crop_h as i32,
            };
            let clipper = hr(unsafe { factory.CreateBitmapClipper() }, "poster clipper")?;
            hr(
                unsafe { clipper.Initialize(&converter, &crop) },
                "poster center crop",
            )?;
            source = clipper.cast().map_err(|error| {
                Error::new(format!("poster clipper HRESULT={}", error.code().0 as u32))
            })?;
        }
        scaled_width = crop_w;
        scaled_height = crop_h;
    } else if fit != "stretch" {
        return Err(Error::new("poster fit policy"));
    }
    let scaler = hr(unsafe { factory.CreateBitmapScaler() }, "poster scaler")?;
    hr(
        unsafe {
            scaler.Initialize(
                &source,
                scaled_width,
                scaled_height,
                WICBitmapInterpolationModeFant,
            )
        },
        "poster scaling",
    )?;
    let bitmap = hr(
        unsafe {
            factory.CreateBitmap(
                width as u32,
                height as u32,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapCacheOnLoad,
            )
        },
        "poster canvas",
    )?;
    let canvas = WICRect {
        X: 0,
        Y: 0,
        Width: width,
        Height: height,
    };
    let lock = hr(
        unsafe { bitmap.Lock(&canvas, WICBitmapLockWrite.0 as u32) },
        "poster canvas lock",
    )?;
    let stride = hr(unsafe { lock.GetStride() }, "poster stride")?;
    let mut byte_count = 0u32;
    let mut data: *mut u8 = std::ptr::null_mut();
    hr(
        unsafe { lock.GetDataPointer(&mut byte_count, &mut data) },
        "poster buffer",
    )?;
    if data.is_null() || byte_count == 0 {
        return Err(Error::new("poster buffer"));
    }
    let stride = stride as usize;
    let byte_count = byte_count as usize;
    let full_overwrite = scaled_width == width as u32 && scaled_height == height as u32;
    if !full_overwrite {
        unsafe {
            std::ptr::write_bytes(data, 0, byte_count);
            for y in 0..height as usize {
                for x in 0..width as usize {
                    *data.add(y * stride + x * 4 + 3) = 255;
                }
            }
        }
    }
    let offset = ((height as u32 - scaled_height) / 2) as usize * stride
        + ((width as u32 - scaled_width) / 2) as usize * 4;
    if offset >= byte_count {
        return Err(Error::new("poster copy bounds"));
    }
    let available = (byte_count - offset) as u32;
    let destination =
        unsafe { std::slice::from_raw_parts_mut(data.add(offset), available as usize) };
    hr(
        unsafe {
            scaler.CopyPixels(
                std::ptr::null(),
                stride as u32,
                &mut destination[..available as usize],
            )
        },
        "poster pixel transfer",
    )?;
    if full_overwrite {
        for y in 0..height as usize {
            let row = unsafe { std::slice::from_raw_parts_mut(data.add(y * stride), width as usize * 4) };
            for px in row.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
    }
    drop(lock);

    let seq = PENDING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let pending_suffix = format!(
        ".pending-{}-{seq}",
        unsafe { windows::Win32::System::Threading::GetCurrentProcessId() }
    );
    let mut pending = path.as_os_str().to_owned();
    pending.push(&pending_suffix);
    let pending = PathBuf::from(pending);
    struct Cleanup {
        path: PathBuf,
        armed: bool,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if self.armed {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
    let mut cleanup = Cleanup {
        path: pending.clone(),
        armed: true,
    };
    {
        let wide = crate::strings::to_wide(&pending.to_string_lossy());
        let stream = hr(unsafe { factory.CreateStream() }, "poster stream")?;
        hr(
            unsafe {
                stream.InitializeFromFilename(
                    windows::core::PCWSTR(wide.as_ptr()),
                    0x4000_0000,
                )
            },
            "poster file",
        )?;
        let com_stream: windows::Win32::System::Com::IStream = stream.cast().map_err(|error| {
            Error::new(format!("poster stream HRESULT={}", error.code().0 as u32))
        })?;
        let encoder = hr(
            unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) },
            "poster PNG",
        )?;
        hr(
            unsafe { encoder.Initialize(&com_stream, WICBitmapEncoderNoCache) },
            "poster encoder",
        )?;
        let mut encoded = None;
        let mut options = None;
        hr(
            unsafe { encoder.CreateNewFrame(&mut encoded, &mut options) },
            "poster encoded frame",
        )?;
        let encoded = encoded.ok_or_else(|| Error::new("poster encoded frame"))?;
        hr(
            unsafe {
                encoded.Initialize(
                    None::<&windows::Win32::System::Com::StructuredStorage::IPropertyBag2>,
                )
            },
            "poster frame initialization",
        )?;
        hr(
            unsafe { encoded.SetSize(width as u32, height as u32) },
            "poster encoded size",
        )?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        hr(
            unsafe { encoded.SetPixelFormat(&mut format) },
            "poster encoded format",
        )?;
        hr(
            unsafe { encoded.WriteSource(&bitmap, std::ptr::null()) },
            "poster encode",
        )?;
        hr(unsafe { encoded.Commit() }, "poster frame commit")?;
        hr(unsafe { encoder.Commit() }, "poster commit")?;
    }
    let facts_after = crate::fileio::file_facts(image).unwrap_or_default();
    if facts_after.size != facts.size || facts_after.modified != facts.modified {
        return Err(Error::new("poster source changed during composition"));
    }
    crate::fileio::publish_file(&pending, &path)?;
    cleanup.armed = false;
    Ok(path)
}

/// Encode already-decoded BGRA pixels as a bounded PNG (UI preview still).
pub fn save_png_from_bgra(
    pixels: &[u8],
    width: u32,
    height: u32,
    path: &Path,
    maximum_width: u32,
    maximum_height: u32,
) -> Result<()> {
    let factory = factory()?;
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| Error::new("preview stride overflow"))?;
    let required = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::new("preview buffer overflow"))?;
    if width == 0 || height == 0 || pixels.len() < required {
        return Err(Error::new("preview pixels"));
    }
    let bitmap = hr(
        unsafe {
            factory.CreateBitmapFromMemory(
                width,
                height,
                &GUID_WICPixelFormat32bppBGRA,
                stride,
                pixels,
            )
        },
        "preview cache source",
    )?;
    let scale = 1.0f64.min(
        (f64::from(maximum_width) / f64::from(width))
            .min(f64::from(maximum_height) / f64::from(height)),
    );
    let cache_width = ((f64::from(width) * scale) as u32).max(1);
    let cache_height = ((f64::from(height) * scale) as u32).max(1);
    let source: IWICBitmapSource = if cache_width == width && cache_height == height {
        bitmap.cast().map_err(|error| {
            Error::new(format!("preview source HRESULT={}", error.code().0 as u32))
        })?
    } else {
        let scaler = hr(
            unsafe { factory.CreateBitmapScaler() },
            "preview cache scaler",
        )?;
        hr(
            unsafe {
                scaler.Initialize(
                    &bitmap,
                    cache_width,
                    cache_height,
                    WICBitmapInterpolationModeFant,
                )
            },
            "bounded preview cache",
        )?;
        scaler.cast().map_err(|error| {
            Error::new(format!("preview scaler HRESULT={}", error.code().0 as u32))
        })?
    };
    let seq = PENDING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let mut temp_name = path.as_os_str().to_owned();
    temp_name.push(format!(
        ".tmp-{}-{seq}",
        unsafe { windows::Win32::System::Threading::GetCurrentProcessId() }
    ));
    let temp = PathBuf::from(temp_name);
    {
        let stream = hr(unsafe { factory.CreateStream() }, "preview PNG stream")?;
        let wide = crate::strings::to_wide(&temp.to_string_lossy());
        hr(
            unsafe {
                stream.InitializeFromFilename(windows::core::PCWSTR(wide.as_ptr()), 0x4000_0000)
            },
            "preview PNG file",
        )?;
        let com_stream: windows::Win32::System::Com::IStream = stream
            .cast()
            .map_err(|error| Error::new(format!("preview stream HRESULT={}", error.code().0 as u32)))?;
        let encoder = hr(
            unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) },
            "preview PNG encoder",
        )?;
        hr(
            unsafe { encoder.Initialize(&com_stream, WICBitmapEncoderNoCache) },
            "preview PNG initialize",
        )?;
        let mut frame = None;
        let mut options = None;
        hr(
            unsafe { encoder.CreateNewFrame(&mut frame, &mut options) },
            "preview PNG frame",
        )?;
        let frame = frame.ok_or_else(|| Error::new("preview PNG frame"))?;
        hr(
            unsafe {
                frame.Initialize(None::<&windows::Win32::System::Com::StructuredStorage::IPropertyBag2>)
            },
            "preview PNG frame initialize",
        )?;
        hr(
            unsafe { frame.SetSize(cache_width, cache_height) },
            "preview PNG size",
        )?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        hr(
            unsafe { frame.SetPixelFormat(&mut format) },
            "preview PNG pixels",
        )?;
        if format != GUID_WICPixelFormat32bppBGRA {
            return Err(Error::new("preview PNG format"));
        }
        hr(
            unsafe { frame.WriteSource(&source, std::ptr::null()) },
            "preview PNG write",
        )?;
        hr(unsafe { frame.Commit() }, "preview PNG commit")?;
        hr(unsafe { encoder.Commit() }, "preview PNG finish")?;
    }
    if let Err(err) = crate::fileio::publish_file(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(err);
    }
    Ok(())
}

fn read_metadata_u32(reader: &IWICMetadataQueryReader, query: &str) -> Option<u32> {
    let wide = crate::strings::to_wide(query);
    let mut prop = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
    let ok = unsafe { reader.GetMetadataByName(windows::core::PCWSTR(wide.as_ptr()), &mut prop) };
    let result = if ok.is_ok() {
        unsafe {
            let inner = &prop.Anonymous.Anonymous;
            let vt = inner.vt;
            if vt == VT_UI1 {
                Some(u32::from(inner.Anonymous.bVal))
            } else if vt == VT_UI2 {
                Some(u32::from(inner.Anonymous.uiVal))
            } else if vt == VT_UI4 {
                Some(inner.Anonymous.ulVal)
            } else if vt == VT_I4 && inner.Anonymous.lVal >= 0 {
                Some(inner.Anonymous.lVal as u32)
            } else {
                None
            }
        }
    } else {
        None
    };
    unsafe {
        let _ = PropVariantClear(&mut prop);
    }
    result
}

/// Inspects an animated GIF by decoding ONLY frame 0 pixels (for preview) and summing frame delays from metadata headers, avoiding allocating all frames.
pub fn inspect_gif_first_frame(path: &Path) -> Result<GifSummary> {
    const MAX_FRAMES: u32 = 512;
    require(path.is_file(), "GIF file")?;
    let factory = factory()?;
    let decoder = open_decoder(&factory, path)?;
    let frame_count = hr(unsafe { decoder.GetFrameCount() }, "GIF frame count")?;
    require(frame_count > 0, "GIF has no frames")?;
    let frame0 = hr(unsafe { decoder.GetFrame(0) }, "GIF frame 0")?;
    let (mut canvas_w, mut canvas_h) = frame_size(&frame0)?;
    if let Ok(global_meta) = unsafe { decoder.GetMetadataQueryReader() } {
        if let (Some(lw), Some(lh)) = (
            read_metadata_u32(&global_meta, "/logscrdesc/Width"),
            read_metadata_u32(&global_meta, "/logscrdesc/Height"),
        ) {
            if lw > 0 && lh > 0 {
                canvas_w = canvas_w.max(lw);
                canvas_h = canvas_h.max(lh);
            }
        }
    }
    if canvas_w == 0 || canvas_h == 0 || u64::from(canvas_w) * u64::from(canvas_h) > 7680 * 4320 {
        return Err(Error::new("GIF canvas dimensions out of range"));
    }
    let (fw, fh) = frame_size(&frame0)?;
    let mut left = 0usize;
    let mut top = 0usize;
    let mut total_delay_ms = 0u32;
    let read_delay = |f: &IWICBitmapFrameDecode| -> u32 {
        unsafe { f.GetMetadataQueryReader() }
            .ok()
            .and_then(|meta| read_metadata_u32(&meta, "/grctlext/Delay"))
            .map(|d| if d == 0 { 100 } else { d.saturating_mul(10).max(20) })
            .unwrap_or(100)
    };
    total_delay_ms = total_delay_ms.saturating_add(read_delay(&frame0));
    if let Ok(meta) = unsafe { frame0.GetMetadataQueryReader() } {
        left = read_metadata_u32(&meta, "/imgdesc/Left").unwrap_or(0) as usize;
        top = read_metadata_u32(&meta, "/imgdesc/Top").unwrap_or(0) as usize;
    }
    let canvas_stride = (canvas_w as usize) * 4;
    let mut canvas = vec![0u8; canvas_stride * (canvas_h as usize)];
    for px in canvas.chunks_exact_mut(4) {
        px[3] = 255;
    }
    if fw > 0 && fh > 0 && u64::from(fw) * u64::from(fh) <= 7680 * 4320 {
        let converter = convert(&factory, &frame0)?;
        let f_stride = (fw as usize) * 4;
        let mut raw = vec![0u8; f_stride * (fh as usize)];
        hr(
            unsafe { converter.CopyPixels(std::ptr::null(), f_stride as u32, &mut raw) },
            "GIF frame 0 pixels",
        )?;
        let max_y = (fh as usize).min((canvas_h as usize).saturating_sub(top));
        let max_x = (fw as usize).min((canvas_w as usize).saturating_sub(left));
        for y in 0..max_y {
            let src_row = &raw[y * f_stride..y * f_stride + max_x * 4];
            let dst_off = (top + y) * canvas_stride + left * 4;
            let dst_row = &mut canvas[dst_off..dst_off + max_x * 4];
            for x in 0..max_x {
                let s = &src_row[x * 4..x * 4 + 4];
                let d = &mut dst_row[x * 4..x * 4 + 4];
                if s[3] > 0 {
                    d[0] = s[0];
                    d[1] = s[1];
                    d[2] = s[2];
                    d[3] = 255;
                }
            }
        }
    }
    drop(frame0);
    let limit = frame_count.min(MAX_FRAMES);
    for idx in 1..limit {
        if let Ok(frame) = unsafe { decoder.GetFrame(idx) } {
            total_delay_ms = total_delay_ms.saturating_add(read_delay(&frame));
        }
    }
    Ok(GifSummary {
        width: canvas_w,
        height: canvas_h,
        frame_count: limit,
        total_delay_ms: total_delay_ms.max(100),
        still: Still::new(canvas_w, canvas_h, canvas),
    })
}

/// What happens to a frame's place before the next one comes.
enum After {
    Keep,
    Clear { left: usize, top: usize, wide: usize, tall: usize },
    Undo(Vec<u8>),
}

/// Plays an animated GIF one picture at a time, so only the current one is in memory.
pub struct GifPlayer {
    factory: IWICImagingFactory,
    decoder: IWICBitmapDecoder,
    count: u32,
    next: u32,
    width: u32,
    height: u32,
    canvas: Vec<u8>,
    raw: Vec<u8>,
    after: After,
}

impl GifPlayer {
    pub fn open(path: &Path) -> Result<Self> {
        require(path.is_file(), "GIF file")?;
        let factory = factory()?;
        let decoder = open_decoder(&factory, path)?;
        let count = hr(unsafe { decoder.GetFrameCount() }, "GIF frame count")?;
        require(count > 0, "GIF has no frames")?;
        let first = hr(unsafe { decoder.GetFrame(0) }, "GIF frame 0")?;
        let (mut width, mut height) = frame_size(&first)?;
        if let Ok(global) = unsafe { decoder.GetMetadataQueryReader() } {
            if let (Some(w), Some(h)) =
                (read_metadata_u32(&global, "/logscrdesc/Width"), read_metadata_u32(&global, "/logscrdesc/Height"))
            {
                if w > 0 && h > 0 {
                    (width, height) = (width.max(w), height.max(h));
                }
            }
        }
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 7680 * 4320 {
            return Err(Error::new("GIF canvas dimensions out of range"));
        }
        let canvas = vec![0u8; width as usize * height as usize * 4];
        Ok(Self { factory, decoder, count, next: 0, width, height, canvas, raw: Vec::new(), after: After::Keep })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    /// Blue, green, red and alpha of each number in a frame, when it is stored that way.
    fn colours_of(&self, frame: &IWICBitmapFrameDecode) -> Option<[[u8; 4]; 256]> {
        unsafe {
            if frame.GetPixelFormat().ok()? != GUID_WICPixelFormat8bppIndexed {
                return None;
            }
            let palette = self.factory.CreatePalette().ok()?;
            frame.CopyPalette(&palette).ok()?;
            let mut said = [0u32; 256];
            let mut count = 0u32;
            palette.GetColors(&mut said, &mut count).ok()?;
            Some(said.map(u32::to_le_bytes))
        }
    }

    /// Writes the next picture and says how long it stays, in milliseconds, and whether it is the last one.
    pub fn next(&mut self, out: &mut Vec<u8>) -> Result<(u32, bool)> {
        let stride = self.width as usize * 4;
        if self.next == 0 {
            for pixel in self.canvas.chunks_exact_mut(4) {
                pixel.copy_from_slice(&[0, 0, 0, 255]);
            }
        } else {
            match std::mem::replace(&mut self.after, After::Keep) {
                After::Keep => {}
                After::Undo(before) => self.canvas = before,
                After::Clear { left, top, wide, tall } => {
                    for y in top..top + tall {
                        let row = &mut self.canvas[y * stride + left * 4..y * stride + (left + wide) * 4];
                        for pixel in row.chunks_exact_mut(4) {
                            pixel.copy_from_slice(&[0, 0, 0, 255]);
                        }
                    }
                }
            }
        }
        let frame = hr(unsafe { self.decoder.GetFrame(self.next) }, "GIF frame")?;
        self.next = (self.next + 1) % self.count;
        let last = self.next == 0;
        let (fw, fh) = frame_size(&frame)?;
        let (mut left, mut top, mut delay, mut disposal) = (0usize, 0usize, 100u32, 0u32);
        if let Ok(meta) = unsafe { frame.GetMetadataQueryReader() } {
            if let Some(d) = read_metadata_u32(&meta, "/grctlext/Delay") {
                delay = if d == 0 { 100 } else { d.saturating_mul(10).max(20) };
            }
            disposal = read_metadata_u32(&meta, "/grctlext/Disposal").unwrap_or(0);
            left = read_metadata_u32(&meta, "/imgdesc/Left").unwrap_or(0) as usize;
            top = read_metadata_u32(&meta, "/imgdesc/Top").unwrap_or(0) as usize;
        }
        if fw > 0 && fh > 0 && u64::from(fw) * u64::from(fh) <= 7680 * 4320 {
            // Numbers of colours take a quarter of the room that colours take.
            let colours = self.colours_of(&frame);
            let from_stride = fw as usize * if colours.is_some() { 1 } else { 4 };
            self.raw.resize(from_stride * fh as usize, 0);
            let read = match &colours {
                Some(_) => unsafe { frame.CopyPixels(std::ptr::null(), from_stride as u32, &mut self.raw) },
                None => {
                    let converter = convert(&self.factory, &frame)?;
                    unsafe { converter.CopyPixels(std::ptr::null(), from_stride as u32, &mut self.raw) }
                }
            };
            hr(read, "GIF frame pixels")?;
            let tall = (fh as usize).min((self.height as usize).saturating_sub(top));
            let wide = (fw as usize).min((self.width as usize).saturating_sub(left));
            self.after = match disposal {
                2 => After::Clear { left, top, wide, tall },
                3 => After::Undo(self.canvas.clone()),
                _ => After::Keep,
            };
            for y in 0..tall {
                let from = &self.raw[y * from_stride..(y + 1) * from_stride];
                let at = (top + y) * stride + left * 4;
                let row = &mut self.canvas[at..at + wide * 4];
                match &colours {
                    Some(colours) => {
                        for (pixel, number) in row.chunks_exact_mut(4).zip(from) {
                            let colour = colours[usize::from(*number)];
                            if colour[3] != 0 {
                                pixel.copy_from_slice(&colour);
                            }
                        }
                    }
                    None => lay_over(row, from),
                }
            }
        }
        out.clear();
        out.extend_from_slice(&self.canvas);
        Ok((delay, last))
    }
}

fn lay_over(under: &mut [u8], over: &[u8]) {
    for (d, s) in under.chunks_exact_mut(4).zip(over.chunks_exact(4)) {
        match s[3] {
            0 => {}
            255 => d.copy_from_slice(s),
            part => {
                let (a, rest) = (u16::from(part), 255 - u16::from(part));
                for k in 0..3 {
                    d[k] = ((u16::from(s[k]) * a + u16::from(d[k]) * rest) / 255) as u8;
                }
                d[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads RUTOVA_PHOTO and writes RUTOVA_PHOTO_OUT"]
    fn enhance_one_photo() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let from = std::env::var("RUTOVA_PHOTO").unwrap();
        let still = read_still(Path::new(&from), 7680, 4320).unwrap();
        let started = std::time::Instant::now();
        let still = enhanced(still, (1920, 1080));
        println!("{}x{} in {:?}", still.width, still.height, started.elapsed());
        let out = std::env::var("RUTOVA_PHOTO_OUT").unwrap();
        save_png_from_bgra(&still.pixels, still.width, still.height, Path::new(&out), still.width, still.height).unwrap();
    }

    #[test]
    fn a_photo_is_made_for_the_largest_side_of_any_screen() {
        let two = [[0, 0, 1920, 1080], [1920, -400, 3000, 1520]];
        assert_eq!(need_of(&two, false), (1920, 1920));
        assert_eq!(need_of(&two, true), (3000, 1920));
        assert_eq!(need_of(&[], false), (1920, 1080));
    }

    #[test]
    fn compose_output_poster_cache_hit_works_on_valid_png() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            )
        };
        let dir = std::env::temp_dir().join(format!(
            "rutova-poster-test-{}",
            unsafe { windows::Win32::System::Threading::GetCurrentProcessId() }
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.png");
        let px = vec![200u8; 64 * 64 * 4];
        save_png_from_bgra(&px, 64, 64, &src, 64, 64).unwrap();
        assert!(png_intact(&src));
        let mapping = OutputMapping {
            monitor: "M1".into(),
            bounds: rutova_core::coverage::Rect::new(0, 0, 128, 72),
            refresh_numerator: 60,
            refresh_denominator: 1,
            ..Default::default()
        };
        let p1 = compose_output_poster(&src, &mapping, "fill", true, Some(&dir)).unwrap();
        let m1 = std::fs::metadata(&p1).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        let p2 = compose_output_poster(&src, &mapping, "fill", true, Some(&dir)).unwrap();
        let m2 = std::fs::metadata(&p2).unwrap().modified().unwrap();
        assert_eq!(p1, p2);
        assert_eq!(m1, m2, "second call must hit cache instead of rewriting PNG");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
