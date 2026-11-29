use exo_delta::{DeltaError, apply_delta_pack, build_full_pack, is_safe_relative_path};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let p = std::env::temp_dir().join(format!(
        "exo-delta-inv-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&p).unwrap();
    p
}

/// Fixed CX-12: is_safe_relative_path rejects NTFS Alternate Data Streams (`:`),
/// space-padded Windows reserved device names (`CON .txt`), and Windows illegal/control chars.
#[test]
fn fixed_cx12_is_safe_relative_path_rejects_ntfs_ads_and_space_padded_reserved() {
    assert!(!is_safe_relative_path("foo.dll:evil"));
    assert!(!is_safe_relative_path("sub/app.exe:$DATA"));
    assert!(!is_safe_relative_path("dir/CON .txt"));
    assert!(!is_safe_relative_path("dir/NUL   .exe"));
    assert!(!is_safe_relative_path("dir/a?b.txt"));
    assert!(!is_safe_relative_path("dir/a\x01b.txt"));
    assert!(is_safe_relative_path("bin/exo-ui.exe"));
}

/// Fixed CX-13: apply::ensure_safe_parent checks every path component for reparse points
/// BEFORE creating any subdirectory, so a pre-existing junction inside out_root never causes
/// any directory creation or write outside out_root.
#[cfg(windows)]
#[test]
fn fixed_cx13_apply_delta_pack_blocks_junction_before_any_external_side_effect() {
    use std::process::Command;

    let src = tmp_dir("cx13-src");
    let out_root = tmp_dir("cx13-out");
    let outside = tmp_dir("cx13-outside");

    fs::create_dir_all(src.join("escape/created_outside")).unwrap();
    fs::write(src.join("escape/created_outside/payload.bin"), b"test").unwrap();

    let (pack, _stats) = build_full_pack(&src, 3).unwrap();

    let junction = out_root.join("escape");
    let status = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &junction.to_string_lossy(),
            &outside.to_string_lossy(),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "mklink /J failed");

    let escaped_dir = outside.join("created_outside");
    assert!(!escaped_dir.exists());

    let res = apply_delta_pack(None, &pack, Some(&out_root), None);
    assert!(
        matches!(res, Err(DeltaError::UnsafePath(_))),
        "expected UnsafePath, got {res:?}"
    );
    assert!(
        !escaped_dir.exists(),
        "no directory may be created outside out_root through a junction"
    );

    let _ = fs::remove_dir(&junction);
    let _ = fs::remove_dir_all(&src);
    let _ = fs::remove_dir_all(&out_root);
    let _ = fs::remove_dir_all(&outside);
}
