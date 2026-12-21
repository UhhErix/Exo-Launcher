//! Chinese text on a Windows without a Chinese font: Exo's copy of Noto Sans SC is read only when
//! a line needs a character no loaded font has, so a PC with its own Chinese fonts never opens it.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const FILE: &str = "NotoSansSC-Regular.otf";

pub(crate) const RANGES: [RangeInclusive<u32>; 10] = [
    0x2E80..=0x2FDF,
    0x3000..=0x303F,
    0x3040..=0x30FF,
    0x3100..=0x312F,
    0x31C0..=0x31EF,
    0x3200..=0x33FF,
    0x3400..=0x4DBF,
    0x4E00..=0x9FFF,
    0xF900..=0xFAFF,
    0xFF00..=0xFFEF,
];

pub(crate) fn beside(exe: &Path) -> Option<PathBuf> {
    Some(exe.parent()?.join("Assets").join("Fonts").join(FILE))
}

pub(crate) fn install(wake: impl Fn() + Send + Sync + 'static) -> bool {
    let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|exe| beside(&exe))
        .filter(|path| path.is_file())
    else {
        return false;
    };
    let wake = Arc::new(wake);
    rune::text::on_demand::set_fetcher(Arc::new(move |url: &str| {
        let (path, wake) = (url.to_owned(), wake.clone());
        let read = std::thread::Builder::new()
            .name("exo-font-read".into())
            .spawn(move || match std::fs::read(&path) {
                Ok(bytes) => {
                    if rune::text::on_demand::complete_load(&path, bytes) {
                        wake();
                    }
                }
                Err(_) => rune::text::on_demand::fail_load(&path),
            });
        if read.is_err() {
            rune::text::on_demand::fail_load(url);
        }
    }));
    rune::text::register_lazy_font_for(path.to_string_lossy().into_owned(), RANGES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmap_covers(font: &[u8], ch: char) -> bool {
        let be16 = |at: usize| u16::from_be_bytes([font[at], font[at + 1]]) as usize;
        let be32 = |at: usize| {
            u32::from_be_bytes([font[at], font[at + 1], font[at + 2], font[at + 3]]) as usize
        };
        let cmap = (0..be16(4))
            .map(|i| 12 + i * 16)
            .find(|&at| &font[at..at + 4] == b"cmap")
            .map(|at| be32(at + 8))
            .expect("cmap");
        (0..be16(cmap + 2)).any(|i| {
            let table = cmap + be32(cmap + 4 + i * 8 + 4);
            be16(table) == 12
                && (0..be32(table + 12)).any(|group| {
                    let at = table + 16 + group * 12;
                    (be32(at)..=be32(at + 4)).contains(&(ch as usize))
                })
        })
    }

    #[test]
    fn the_shipped_font_draws_the_names_windows_left_as_boxes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/fonts")
            .join(FILE);
        let font = std::fs::read(path).expect("Noto Sans SC ships beside the Exo fonts");
        assert_eq!(&font[..4], b"OTTO");
        for ch in ['输', '入', '中', '文', 'あ', '。', '！'] {
            assert!(cmap_covers(&font, ch), "{ch} is in the font");
            assert!(
                RANGES.iter().any(|range| range.contains(&(ch as u32))),
                "{ch} asks for the font"
            );
        }
        for ch in ['A', 'é', '—', '한'] {
            assert!(
                !RANGES.iter().any(|range| range.contains(&(ch as u32))),
                "{ch} never opens the font"
            );
        }
    }

    #[test]
    fn the_font_is_looked_for_in_the_installed_fonts_folder() {
        let exe = Path::new(r"C:\Program Files\Exo Launcher\exo-ui.exe");
        assert_eq!(
            beside(exe),
            Some(PathBuf::from(
                r"C:\Program Files\Exo Launcher\Assets\Fonts\NotoSansSC-Regular.otf"
            ))
        );
    }
}
