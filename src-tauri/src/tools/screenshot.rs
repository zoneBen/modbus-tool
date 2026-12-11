//! Screen capture and clipboard support for the built-in screenshot tool.

use base64::Engine;
use serde::Serialize;

use super::model::{ToolErrorDto, ToolResult};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotCaptureDto {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub data_url: String,
}

#[cfg(windows)]
pub fn capture() -> ToolResult<ScreenshotCaptureDto> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    let (x, y, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if width <= 0 || height <= 0 {
        return Err(ToolErrorDto::new(
            "screenshotBounds",
            "Could not determine the virtual screen size",
        ));
    }
    let (width_u32, height_u32) = (width as u32, height as u32);
    let mut buffer = vec![0u8; width_u32 as usize * height_u32 as usize * 4];

    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err(ToolErrorDto::new(
                "screenshotCapture",
                "Could not get the screen device context",
            ));
        }
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        if memory.is_invalid() || bitmap.is_invalid() {
            ReleaseDC(None, screen);
            return Err(ToolErrorDto::new(
                "screenshotCapture",
                "Could not create a compatible bitmap",
            ));
        }
        let previous = SelectObject(memory, bitmap.into());
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: width_u32 * height_u32 * 4,
                ..Default::default()
            },
            ..Default::default()
        };
        let copied = BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY);
        let rows = if copied.is_ok() {
            GetDIBits(
                memory,
                bitmap,
                0,
                height_u32,
                Some(buffer.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        SelectObject(memory, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        if rows != height {
            return Err(ToolErrorDto::new(
                "screenshotCapture",
                "Could not read the screen bitmap",
            ));
        }
    }

    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let png = encode_png(&buffer, width_u32, height_u32)?;
    let data_url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    Ok(ScreenshotCaptureDto {
        x,
        y,
        width: width_u32,
        height: height_u32,
        data_url,
    })
}

#[cfg(not(windows))]
pub fn capture() -> ToolResult<ScreenshotCaptureDto> {
    Err(ToolErrorDto::new(
        "screenshotUnsupported",
        "Screen capture is currently supported on Windows only",
    ))
}

#[cfg(windows)]
pub fn copy_png(data_url: &str) -> ToolResult<()> {
    let payload = data_url
        .split_once(',')
        .map(|(_, value)| value)
        .unwrap_or(data_url);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|error| ToolErrorDto::new("screenshotClipboard", error.to_string()))?;
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|error| ToolErrorDto::new("screenshotClipboard", error.to_string()))?;
    let size = reader.output_buffer_size().ok_or_else(|| {
        ToolErrorDto::new("screenshotClipboard", "Screenshot buffer is too large")
    })?;
    let mut buffer = vec![0u8; size];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|error| ToolErrorDto::new("screenshotClipboard", error.to_string()))?;
    let data = &buffer[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgba => copy_pixels(info.width, info.height, data),
        png::ColorType::Rgb => {
            let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
            for pixel in data.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            copy_pixels(info.width, info.height, &rgba)
        }
        png::ColorType::Grayscale => {
            let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
            for value in data {
                rgba.extend_from_slice(&[*value, *value, *value, 255]);
            }
            copy_pixels(info.width, info.height, &rgba)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
            for pixel in data.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            copy_pixels(info.width, info.height, &rgba)
        }
        _ => Err(ToolErrorDto::new(
            "screenshotClipboard",
            "Unsupported screenshot color format",
        )),
    }
}

#[cfg(windows)]
fn copy_pixels(width: u32, height: u32, rgba: &[u8]) -> ToolResult<()> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    const CF_DIB: u32 = 8;
    if width == 0 || height == 0 {
        return Err(ToolErrorDto::new(
            "screenshotClipboard",
            "The screenshot is empty",
        ));
    }
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(ToolErrorDto::new(
            "screenshotClipboard",
            "Unexpected screenshot buffer size",
        ));
    }
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        biSizeImage: expected as u32,
        ..Default::default()
    };
    let header_bytes = unsafe {
        std::slice::from_raw_parts(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            std::mem::size_of::<BITMAPINFOHEADER>(),
        )
    };
    let mut pixels = rgba.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }

    unsafe {
        let mut opened = false;
        for _ in 0..12 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        if !opened {
            return Err(ToolErrorDto::new(
                "screenshotClipboard",
                "Could not open the clipboard",
            ));
        }
        let result = (|| -> ToolResult<()> {
            EmptyClipboard()
                .map_err(|error| ToolErrorDto::new("screenshotClipboard", error.to_string()))?;
            let total = header_bytes.len() + pixels.len();
            let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, total)
                .map_err(|error| ToolErrorDto::new("screenshotClipboard", error.to_string()))?;
            let pointer = GlobalLock(memory);
            if pointer.is_null() {
                return Err(ToolErrorDto::new(
                    "screenshotClipboard",
                    "Could not lock clipboard memory",
                ));
            }
            std::ptr::copy_nonoverlapping(
                header_bytes.as_ptr(),
                pointer.cast::<u8>(),
                header_bytes.len(),
            );
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                pointer.cast::<u8>().add(header_bytes.len()),
                pixels.len(),
            );
            let _ = GlobalUnlock(memory);
            SetClipboardData(CF_DIB, Some(HANDLE(memory.0)))
                .map_err(|error| ToolErrorDto::new("screenshotClipboard", error.to_string()))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn copy_png(_data_url: &str) -> ToolResult<()> {
    Err(ToolErrorDto::new(
        "screenshotUnsupported",
        "Copying screenshots is currently supported on Windows only",
    ))
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> ToolResult<Vec<u8>> {
    let mut output = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut output, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| ToolErrorDto::new("screenshotEncode", error.to_string()))?;
        writer
            .write_image_data(rgba)
            .map_err(|error| ToolErrorDto::new("screenshotEncode", error.to_string()))?;
    }
    Ok(output)
}
