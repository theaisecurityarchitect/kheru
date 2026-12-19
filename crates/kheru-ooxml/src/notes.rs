//! What cameras and programs note in photos and films besides what is seen
//! and heard: where and when they were taken, with what, by whom, and small
//! previews that may still show what was cut away. It is taken out before a
//! file is passed on.

/// The picture without such notes. What is seen stays byte for byte as it
/// is, and so do the colour profile and the resolution. A file of another
/// kind, or one that does not hold together, stays as it is.
pub fn plain_picture(data: Vec<u8>) -> Vec<u8> {
    let plain = if data.starts_with(&[0xFF, 0xD8]) {
        jpeg(&data)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(&data)
    } else {
        None
    };
    plain.unwrap_or(data)
}

fn jpeg(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    out.extend(&data[..2]);
    let mut at = 2usize;
    loop {
        if *data.get(at)? != 0xFF {
            return None;
        }
        while *data.get(at + 1)? == 0xFF {
            at += 1;
        }
        let marker = data[at + 1];
        match marker {
            // The end: what follows is a preview or a short film.
            0xD9 => {
                out.extend([0xFF, 0xD9]);
                return Some(out);
            }
            0x01 | 0xD0..=0xD7 => {
                out.extend([0xFF, marker]);
                at += 2;
                continue;
            }
            _ => {}
        }
        let long = usize::from(u16::from_be_bytes([*data.get(at + 2)?, *data.get(at + 3)?]));
        let end = at.checked_add(2 + long)?;
        let body = data.get(at + 4..end)?;
        let stays = match marker {
            // Colours are read by these.
            0xE0 => body.starts_with(b"JFIF\0"),
            0xE2 => body.starts_with(b"ICC_PROFILE\0"),
            0xEE => body.starts_with(b"Adobe"),
            0xE1..=0xEF | 0xFE => false,
            _ => true,
        };
        if stays {
            out.extend(&data[at..end]);
        }
        at = end;
        if marker == 0xDA {
            // The pixels go on to the next mark that is none of theirs.
            let mut next = at;
            loop {
                let Some(step) = data[next..].iter().position(|b| *b == 0xFF) else {
                    // Cut off: what there is stays.
                    out.extend(&data[at..]);
                    return Some(out);
                };
                next += step;
                match data.get(next + 1) {
                    Some(0 | 0xD0..=0xD7) => next += 2,
                    Some(0xFF) => next += 1,
                    Some(_) => break,
                    None => {
                        out.extend(&data[at..]);
                        return Some(out);
                    }
                }
            }
            out.extend(&data[at..next]);
            at = next;
        }
    }
}

fn png(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    out.extend(&data[..8]);
    let mut at = 8usize;
    loop {
        let long: [u8; 4] = data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        let end = at
            .checked_add(12)?
            .checked_add(u32::from_be_bytes(long) as usize)?;
        let kind = data.get(at + 4..at + 8)?;
        let part = data.get(at..end)?;
        // What has to be understood begins with a capital letter; of the
        // rest only what changes how the pixels look stays.
        let stays = kind[0].is_ascii_uppercase()
            || matches!(
                kind,
                b"tRNS"
                    | b"gAMA"
                    | b"cHRM"
                    | b"sRGB"
                    | b"iCCP"
                    | b"cICP"
                    | b"sBIT"
                    | b"bKGD"
                    | b"pHYs"
                    | b"acTL"
                    | b"fcTL"
                    | b"fdAT"
            );
        if stays {
            out.extend(part);
        }
        if kind == b"IEND" {
            return Some(out);
        }
        at = end;
    }
}

/// Takes the notes out of a film or sound in an MP4 or QuickTime file. The
/// places they had become free space, so that nothing moves.
pub fn clear_film(data: &mut [u8]) {
    // The kinds of boxes that hold others, and how deep they are looked at.
    let mut todo = vec![(0, data.len(), true)];
    let mut left = 10_000usize;
    while let Some((mut at, end, top)) = todo.pop() {
        while let Some(head) = data.get(at..).filter(|_| at < end).and_then(|d| d.get(..8)) {
            if left == 0 {
                return;
            }
            left -= 1;
            let kind: [u8; 4] = [head[4], head[5], head[6], head[7]];
            let (start, long) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
                0 => (8, end - at),
                1 => {
                    let Some(long) = data.get(at + 8..at + 16).and_then(|l| l.try_into().ok())
                    else {
                        break;
                    };
                    let long = u64::from_be_bytes(long);
                    (16, usize::try_from(long).unwrap_or(usize::MAX))
                }
                n => (8, n as usize),
            };
            let Some(next) = at.checked_add(long).filter(|n| long >= start && *n <= end) else {
                break;
            };
            match &kind {
                b"udta" | b"meta" | b"uuid" => {
                    data[at + 4..at + 8].copy_from_slice(b"free");
                    data[at + start..next].fill(0);
                }
                b"moov" if top => todo.push((at + start, next, false)),
                b"trak" if !top => todo.push((at + start, next, false)),
                _ => {}
            }
            at = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(marker: u8, body: &[u8]) -> Vec<u8> {
        let long = (body.len() as u16 + 2).to_be_bytes();
        [&[0xFF, marker], &long[..], body].concat()
    }

    #[test]
    fn notes_of_a_camera_are_taken_out_of_a_jpeg() {
        let scan = [part(0xDA, &[1, 2, 3]), vec![9, 0xFF, 0, 8, 0xFF, 0xD0, 7]].concat();
        let seen = [
            vec![0xFF, 0xD8],
            part(0xE0, b"JFIF\0rest"),
            part(0xE2, b"ICC_PROFILE\0colours"),
            part(0xDB, b"table"),
            scan.clone(),
            part(0xC4, b"codes"),
            scan.clone(),
            vec![0xFF, 0xD9],
        ];
        let noted = [
            seen[0].clone(),
            part(0xE1, b"Exif\0\0where"),
            seen[1].clone(),
            part(0xE2, b"MPF\0previews"),
            seen[2].clone(),
            part(0xED, b"Photoshop 3.0\0who"),
            seen[3].clone(),
            part(0xFE, b"a comment"),
            seen[4].clone(),
            seen[5].clone(),
            seen[6].clone(),
            seen[7].clone(),
            b"a short film".to_vec(),
        ]
        .concat();
        assert_eq!(plain_picture(noted.clone()), seen.concat());
        assert_eq!(plain_picture(seen.concat()), seen.concat());
        // What is cut off or damaged does no harm.
        for at in 0..noted.len() {
            plain_picture(noted[..at].to_vec());
            let mut other = noted.clone();
            other[at] ^= 0x5A;
            plain_picture(other);
        }
    }

    #[test]
    fn notes_are_taken_out_of_a_png() {
        let chunk = |kind: &[u8], body: &[u8]| {
            let long = (body.len() as u32).to_be_bytes();
            [&long[..], kind, body, &[1, 2, 3, 4]].concat()
        };
        let start = b"\x89PNG\r\n\x1a\n".to_vec();
        let (head, shown) = (chunk(b"IHDR", b"size"), chunk(b"pHYs", b"points"));
        let (pixels, end) = (chunk(b"IDAT", b"pixels"), chunk(b"IEND", b""));
        let noted = [
            start.clone(),
            head.clone(),
            chunk(b"eXIf", b"where"),
            shown.clone(),
            chunk(b"iTXt", b"who"),
            pixels.clone(),
            chunk(b"tIME", b"when"),
            end.clone(),
            b"more".to_vec(),
        ]
        .concat();
        let plain = [start, head, shown, pixels, end].concat();
        assert_eq!(plain_picture(noted.clone()), plain);
        for at in 0..noted.len() {
            plain_picture(noted[..at].to_vec());
        }
    }

    #[test]
    fn notes_of_a_film_become_free_space() {
        let boxed = |kind: &[u8], body: &[u8]| {
            [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
        };
        let track = boxed(
            b"trak",
            &[boxed(b"tkhd", b"t"), boxed(b"udta", b"name")].concat(),
        );
        let moov = [
            boxed(b"mvhd", b"m"),
            track,
            boxed(b"udta", &boxed(b"\xA9xyz", b"+48.1+011.5/")),
            boxed(b"meta", b"location"),
        ]
        .concat();
        let film = [
            boxed(b"ftyp", b"qt  "),
            boxed(b"mdat", b"udta and meta are only words here"),
            boxed(b"moov", &moov),
            boxed(b"uuid", b"more"),
        ]
        .concat();
        let mut plain = film.clone();
        clear_film(&mut plain);
        assert_eq!(plain.len(), film.len());
        let has = |d: &[u8], w: &[u8]| d.windows(w.len()).any(|x| x == w);
        for gone in [&b"+48.1"[..], b"location", b"name", b"more"] {
            assert!(has(&film, gone) && !has(&plain, gone));
        }
        assert!(has(&plain, b"udta and meta are only words here"));
        assert!(has(&plain, b"tkhd") && has(&plain, b"mvhd"));
        for at in 0..film.len() {
            clear_film(&mut film[..at].to_vec());
            let mut other = film.clone();
            other[at] ^= 0xFF;
            clear_film(&mut other);
        }
    }
}
