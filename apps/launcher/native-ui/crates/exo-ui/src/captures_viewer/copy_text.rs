use super::{AppState, CaptureOverlay, DecodedCapture, EditorSnapshot, SnipEditorState, Tx};
use std::sync::{Arc, mpsc};

const FAILED: &str = "Couldn’t read text from this snip.";
const EMPTY: &str = "No text found in this snip.";
type Reading = Result<String, &'static str>;

#[derive(Clone, Copy, Debug)]
struct Target {
    editor: u64,
    revision: u64,
    clipboard: u32,
}

#[derive(Debug)]
pub(crate) struct TextRead {
    target: Option<Target>,
    result: mpsc::Receiver<Reading>,
}

impl SnipEditorState {
    pub(super) fn can_read_text(&self) -> bool {
        self.image.decode_count > 0 && !self.decoding && self.decode_error.is_none() && !self.saving
    }
}

impl Target {
    fn current(&self, state: &AppState) -> bool {
        let ui = &state.media.captures_ui;
        ui.prompt.is_none()
            && matches!(
                &ui.overlay,
                Some(CaptureOverlay::Editor(ed))
                    if ed.exec_id == self.editor && ed.revision == self.revision && ed.can_read_text()
            )
    }
}

impl AppState {
    // Keep the worker slot occupied until it drains, even if a newer action wins.
    pub(crate) fn cancel_snip_text(&mut self) {
        if let Some(read) = &mut self.media.captures_ui.text_read {
            read.target = None;
        }
    }

    pub(super) fn snip_editor_copy_text(&mut self) {
        let ui = &mut self.media.captures_ui;
        let Some(CaptureOverlay::Editor(ed)) = &ui.overlay else {
            return;
        };
        if ui.text_read.is_some() || ui.prompt.is_some() || !ed.can_read_text() {
            return;
        }
        let target = Target {
            editor: ed.exec_id,
            revision: ed.revision,
            clipboard: platform::clipboard_sequence(),
        };
        let image = Arc::clone(&ed.image);
        let edits = ed.snapshot();
        let handle = self.handle.clone();
        let (send, result) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("exo-snip-text".into())
            .spawn(move || {
                let reading = platform::recognize(&image, &edits);
                if send.send(reading).is_ok()
                    && let Some(handle) = handle
                {
                    handle.wake();
                }
            });
        if worker.is_ok() {
            ui.text_read = Some(TextRead {
                target: Some(target),
                result,
            });
        } else {
            self.capture_error("cap-editor-copy-text", "Couldn't copy text", FAILED);
        }
    }

    pub(super) fn poll_snip_text(&mut self, tx: &mut Tx) -> bool {
        let slot = &mut self.media.captures_ui.text_read;
        let Some(read) = slot else { return false };
        let result = match read.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err(FAILED),
        };
        let target = read.target;
        *slot = None;
        let Some(target) = target.filter(|t| t.current(self)) else {
            return true;
        };
        if target.clipboard != platform::clipboard_sequence() {
            return true;
        }
        match result {
            Ok(text) if !text.trim().is_empty() => {
                tx.copy_then(text, move |s: &mut AppState, result, _| {
                    if target.current(s) {
                        if result.is_ok() {
                            s.answers
                                .stage("cap-editor-copy-text", exo_kit::Answer::done("Copied"));
                        } else {
                            s.capture_error(
                                "cap-editor-copy-text",
                                "Couldn't copy text",
                                "Couldn’t copy text to the clipboard.",
                            );
                        }
                    }
                });
            }
            Ok(_) => {
                self.answers.stage(
                    "cap-editor-copy-text",
                    exo_kit::Answer::failed("No text found", EMPTY),
                );
            }
            Err(message) => {
                self.capture_error("cap-editor-copy-text", "Couldn't copy text", message);
            }
        }
        true
    }
}

#[cfg(all(test, windows))]
mod tests;

#[cfg(windows)]
mod platform {
    use super::*;
    use image::{GrayImage, Luma};
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

    pub(super) fn clipboard_sequence() -> u32 {
        // No clipboard contents are read.
        unsafe { GetClipboardSequenceNumber() }
    }

    pub(super) fn pixels(
        image: &DecodedCapture,
        edits: &EditorSnapshot,
        limit: u32,
    ) -> Result<GrayImage, &'static str> {
        if limit < 4 {
            return Err(FAILED);
        }
        let gray = |width, height, rgba: &[u8], crop: Option<exo_kit::image_canvas::CropRect>| {
            let (left, top, w, h) =
                crop.map_or((0, 0, width, height), |c| c.to_pixels(width, height));
            GrayImage::from_fn(w, h, |x, y| {
                let i = (((top + y) * width + left + x) * 4) as usize;
                let [r, g, b, a] = [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]].map(u32::from);
                // Composite on the editor's dark ground; invisible pixels must stay unreadable.
                Luma([(((54 * r + 183 * g + 19 * b) * a) / (256 * 255)) as u8])
            })
        };
        // An unmarked crop needs only its own rows from the decoded snip. Marked
        // snips use the exact same crop and annotation rasterizer as Save.
        let raw = if edits.annotations.is_empty() {
            image
                .pixels
                .with_rgba(|w, h, bytes| gray(w, h, bytes, edits.crop))
        } else {
            None
        };
        let bitmap = match raw {
            Some(bitmap) => bitmap,
            None => {
                let (w, h, rgba) = image
                    .export_edit(&edits.annotations, edits.crop)
                    .map_err(|_| FAILED)?;
                gray(w, h, &rgba, None)
            }
        };
        let limit = limit.min(4096);
        if bitmap.width().max(bitmap.height()) > limit {
            Ok(image::DynamicImage::ImageLuma8(bitmap)
                .thumbnail(limit, limit)
                .into_luma8())
        } else {
            Ok(bitmap)
        }
    }

    pub(super) fn recognize(image: &DecodedCapture, edits: &EditorSnapshot) -> Reading {
        // This is a dedicated worker. Release all WinRT objects before leaving its apartment.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| FAILED)?;
        let result = read(image, edits);
        unsafe { RoUninitialize() };
        result
    }

    fn read(image: &DecodedCapture, edits: &EditorSnapshot) -> Reading {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|_| "Add text recognition for your language in Windows Settings.")?;
        let gray = pixels(
            image,
            edits,
            OcrEngine::MaxImageDimension().map_err(|_| FAILED)?,
        )?;
        let (w, h) = gray.dimensions();
        if w < 4 || h < 4 {
            return Ok(String::new());
        }
        let buffer = CryptographicBuffer::CreateFromByteArray(gray.as_raw()).map_err(|_| FAILED)?;
        drop(gray);
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Gray8,
            w as i32,
            h as i32,
        )
        .map_err(|_| FAILED)?;
        drop(buffer);
        let op = engine.RecognizeAsync(&bitmap).map_err(|_| FAILED)?;
        let (send, recv) = mpsc::channel();
        op.when(move |result| {
            let _ = send.send(result);
        })
        .map_err(|_| FAILED)?;
        let Ok(result) = recv.recv_timeout(std::time::Duration::from_secs(12)) else {
            let _ = op.Cancel();
            return Err("Text recognition timed out. Try a smaller crop.");
        };
        let lines = result.and_then(|r| r.Lines()).map_err(|_| FAILED)?;
        let mut text = String::new();
        for i in 0..lines.Size().map_err(|_| FAILED)? {
            let line = lines
                .GetAt(i)
                .and_then(|l| l.Text())
                .map_err(|_| FAILED)?
                .to_string_lossy();
            let line = line.trim();
            if !line.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(line);
            }
        }
        Ok(text)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub(super) fn clipboard_sequence() -> u32 {
        0
    }
    pub(super) fn recognize(_: &DecodedCapture, _: &EditorSnapshot) -> Reading {
        Err(FAILED)
    }
}
