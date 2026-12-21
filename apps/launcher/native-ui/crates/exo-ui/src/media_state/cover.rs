use super::*;

pub fn validate_cover_image(bytes: &[u8]) -> Result<String, &'static str> {
    if bytes.len() > MAX_COVER_UPLOAD_BYTES {
        return Err("Choose a picture smaller than 4 MB.");
    }
    if bytes.len() < 24 {
        return Err("Choose a JPEG or PNG picture.");
    }
    if bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let (w, h) = jpeg_dimensions(bytes).ok_or("Choose a JPEG or PNG picture.")?;
        if w.min(h) < 300 {
            return Err("Choose a picture at least 300 by 300 pixels.");
        }
        return Ok(format!(
            "data:image/jpeg;base64,{}",
            exo_rpc::base64::encode(bytes)
        ));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w.min(h) < 300 {
            return Err("Choose a picture at least 300 by 300 pixels.");
        }
        return Err("Spotify requires a JPEG cover picture.");
    }
    Err("Choose a JPEG or PNG picture.")
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        if matches!(
            marker,
            0xC0 | 0xC1
                | 0xC2
                | 0xC3
                | 0xC5
                | 0xC6
                | 0xC7
                | 0xC9
                | 0xCA
                | 0xCB
                | 0xCD
                | 0xCE
                | 0xCF
        ) && seg_len >= 7
        {
            let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return Some((w, h));
        }
        i += seg_len;
    }
    None
}
