//! PDF export through the app's own WebView2 runtime (no external browser).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

use super::md_pdf::{self, MdPdfInput, MdPdfResultDto};
use super::md_pdf_style;
use super::model::{ToolErrorDto, ToolResult};

const MM_PER_INCH: f64 = 25.4;

pub async fn export(app: &AppHandle, input: &MdPdfInput, path: &str) -> ToolResult<MdPdfResultDto> {
    let started = Instant::now();
    let target = Path::new(path);
    if target.extension().and_then(|value| value.to_str()) != Some("pdf") {
        return Err(ToolErrorDto::new(
            "mdPdfPath",
            "Choose a file name ending in .pdf",
        ));
    }
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| ToolErrorDto::new("mdPdfPath", error.to_string()))?;
    }
    if target.exists() {
        std::fs::remove_file(target)
            .map_err(|error| ToolErrorDto::new("mdPdfPath", error.to_string()))?;
    }
    let html = md_pdf::render(input);
    #[cfg(windows)]
    {
        render_with_webview2(app, input, html, target).await?;
    }
    #[cfg(not(windows))]
    {
        let _ = (app, html);
        return Err(ToolErrorDto::new(
            "mdPdfUnsupported",
            "PDF export currently requires Windows WebView2",
        ));
    }
    let bytes = std::fs::metadata(target)
        .map_err(|error| ToolErrorDto::new("mdPdfWrite", error.to_string()))?
        .len();
    Ok(MdPdfResultDto {
        path: target.to_string_lossy().into_owned(),
        bytes,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(windows)]
async fn render_with_webview2(
    app: &AppHandle,
    input: &MdPdfInput,
    html: String,
    target: &Path,
) -> ToolResult<()> {
    let label = format!("mdpdf-{}", Uuid::new_v4());
    let html = Arc::new(html);
    let injected = Arc::new(AtomicBool::new(false));
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("pdf-render.html".into()))
        .title("Markdown PDF")
        .visible(false)
        .decorations(false)
        .skip_taskbar(true)
        .focused(false)
        .inner_size(900.0, 1200.0)
        .on_page_load({
            let html = html.clone();
            let injected = injected.clone();
            move |window, payload| {
                if payload.event() != tauri::webview::PageLoadEvent::Finished {
                    return;
                }
                if injected.swap(true, Ordering::SeqCst) {
                    return;
                }
                if let Ok(encoded) = serde_json::to_string(html.as_str()) {
                    let _ = window.eval(payload_script(&encoded));
                }
            }
        })
        .build()
        .map_err(|error| ToolErrorDto::new("mdPdfWindow", error.to_string()))?;

    let result = wait_and_print(&window, input, target).await;
    let _ = window.close();
    result
}

#[cfg(windows)]
fn payload_script(encoded_html: &str) -> String {
    format!(
        r#"(function () {{
  const html = {encoded_html};
  document.open();
  document.write(html);
  document.close();
  window.__pdfReady = false;
  const afterImages = () => Promise.all(
    Array.from(document.images).map((img) =>
      img.complete ? Promise.resolve() : new Promise((resolve) => {{
        img.addEventListener("load", resolve, {{ once: true }});
        img.addEventListener("error", resolve, {{ once: true }});
      }})
    )
  );
  const fonts = document.fonts ? document.fonts.ready : Promise.resolve();
  Promise.resolve(fonts).then(afterImages).then(() => {{
    window.__pdfReady = true;
  }}).catch(() => {{
    window.__pdfReady = true;
  }});
}})();"#
    )
}

#[cfg(windows)]
async fn wait_and_print(
    window: &tauri::WebviewWindow,
    input: &MdPdfInput,
    target: &Path,
) -> ToolResult<()> {
    let mut ready = false;
    for _ in 0..80 {
        if eval_ready(window).await {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !ready {
        return Err(ToolErrorDto::new(
            "mdPdfRender",
            "The document did not finish rendering in time",
        ));
    }
    tokio::time::sleep(Duration::from_millis(120)).await;

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let tx_error = tx.clone();
    let path = target.to_string_lossy().into_owned();
    let paper = input.paper.clone();
    let style = input.style.clone();
    let landscape = input.landscape;
    let header_footer = input.header_footer;

    window
        .with_webview(move |platform| {
            let outcome = print_platform(
                platform,
                &path,
                &paper,
                &style,
                landscape,
                header_footer,
                tx,
            );
            if let Err(error) = outcome {
                let _ = tx_error.send(Err(error));
            }
        })
        .map_err(|error| ToolErrorDto::new("mdPdfPrint", error.to_string()))?;

    let completed = tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(120)))
        .await
        .map_err(|error| ToolErrorDto::new("mdPdfPrint", error.to_string()))?;
    match completed {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(ToolErrorDto::new("mdPdfPrint", error)),
        Err(_) => Err(ToolErrorDto::new(
            "mdPdfTimeout",
            "Timed out while printing the PDF",
        )),
    }
}

#[cfg(windows)]
async fn eval_ready(window: &tauri::WebviewWindow) -> bool {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    if window
        .eval_with_callback("window.__pdfReady === true", move |value| {
            let _ = tx.send(value);
        })
        .is_err()
    {
        return false;
    }
    match tokio::time::timeout(Duration::from_millis(400), rx.recv()).await {
        Ok(Some(value)) => {
            let value = value.trim();
            value == "true" || value == "\"true\""
        }
        _ => false,
    }
}

#[cfg(windows)]
fn print_platform(
    platform: tauri::webview::PlatformWebview,
    path: &str,
    paper: &str,
    style: &str,
    landscape: bool,
    header_footer: bool,
    tx: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_7, ICoreWebView2Environment6,
    };
    use webview2_com::PrintToPdfCompletedHandler;
    use windows::core::{HSTRING, Interface};

    let environment = platform.environment();
    let environment = environment
        .cast::<ICoreWebView2Environment6>()
        .map_err(|error| error.to_string())?;
    let settings = unsafe {
        environment
            .CreatePrintSettings()
            .map_err(|error| error.to_string())?
    };
    configure(&settings, paper, style, landscape, header_footer)?;

    let controller = platform.controller();
    let core = unsafe {
        controller
            .CoreWebView2()
            .map_err(|error| error.to_string())?
    };
    let core = core
        .cast::<ICoreWebView2_7>()
        .map_err(|error| error.to_string())?;

    let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, success| {
        let outcome = match result {
            Ok(()) if success => Ok(()),
            Ok(()) => Err("WebView2 reported the PDF was not created".to_owned()),
            Err(error) => Err(error.to_string()),
        };
        let _ = tx.send(outcome);
        Ok(())
    }));
    let path = HSTRING::from(path);
    unsafe {
        core.PrintToPdf(&path, &settings, &handler)
            .map_err(|error| error.to_string())
    }
}

#[cfg(windows)]
fn configure(
    settings: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2PrintSettings,
    paper: &str,
    style: &str,
    landscape: bool,
    header_footer: bool,
) -> Result<(), String> {
    let (mut width, mut height) = if paper == "letter" {
        (8.5, 11.0)
    } else {
        (8.27, 11.69)
    };
    if landscape {
        std::mem::swap(&mut width, &mut height);
    }
    let (vertical, horizontal) = md_pdf_style::margins(style);
    let top = vertical / MM_PER_INCH;
    let side = horizontal / MM_PER_INCH;
    unsafe {
        settings
            .SetPageWidth(width)
            .map_err(|error| error.to_string())?;
        settings
            .SetPageHeight(height)
            .map_err(|error| error.to_string())?;
        settings
            .SetMarginTop(top)
            .map_err(|error| error.to_string())?;
        settings
            .SetMarginBottom(top)
            .map_err(|error| error.to_string())?;
        settings
            .SetMarginLeft(side)
            .map_err(|error| error.to_string())?;
        settings
            .SetMarginRight(side)
            .map_err(|error| error.to_string())?;
        settings
            .SetScaleFactor(1.0)
            .map_err(|error| error.to_string())?;
        settings
            .SetShouldPrintBackgrounds(true)
            .map_err(|error| error.to_string())?;
        settings
            .SetShouldPrintHeaderAndFooter(header_footer)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
