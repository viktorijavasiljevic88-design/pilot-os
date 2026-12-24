//! A small PNG writer: 8 bits each of red, green and blue, no compression.
//!
//! PNG wants its points packed with "deflate". Deflate has a way to store
//! bytes as they are, in blocks of up to 65,535. That is enough here: a
//! picture of the screen is 2.4 MB, and nothing from outside the project is
//! needed.

/// A PNG file. `rgb` holds three bytes for each point, row after row.
pub fn encode(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    assert!(
        width > 0 && height > 0,
        "a picture needs at least one point"
    );
    let line = width as usize * 3;
    assert_eq!(
        rgb.len(),
        line * height as usize,
        "three bytes for each point"
    );

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    // 8 bits per colour; colour type 2 = red, green, blue; then the only
    // packing and filter methods there are; not interlaced.
    head.extend([8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &head);

    // Every row starts with a byte that says how it was filtered: 0 = not at all.
    let mut rows = Vec::with_capacity((line + 1) * height as usize);
    for row in rgb.chunks(line) {
        rows.push(0);
        rows.extend_from_slice(row);
    }
    chunk(&mut out, b"IDAT", &stored(&rows));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// One part of a PNG file: length, name, data, and a sum over name and data.
fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(name);
    out.extend(data);
    out.extend(crc32(&[name, data]).to_be_bytes());
}

/// The bytes in the zlib form, stored and not packed.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut blocks = data.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        let len = block.len() as u16;
        // 1 = this is the last block; then the length, twice: plain and with every bit turned.
        out.push(u8::from(blocks.peek().is_none()));
        out.extend(len.to_le_bytes());
        out.extend((!len).to_le_bytes());
        out.extend(block);
    }
    out.extend(adler32(data).to_be_bytes());
    out
}

/// The sum that PNG puts at the end of each part (CRC-32).
pub fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for byte in parts.iter().flat_map(|part| part.iter()) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// The sum that zlib puts at the end of its bytes (Adler-32).
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // 5,552 bytes are the most that can be added before the sums must be cut down.
    for part in data.chunks(5552) {
        for byte in part {
            a += u32::from(*byte);
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Reads a PNG file as far as this writer makes them: checks every sum
    /// and gives width, height and the points.
    pub fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "the first eight bytes");
        let (mut at, mut size, mut packed, mut names) = (8, (0, 0), Vec::new(), Vec::new());
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let (name, data) = (&png[at + 4..at + 8], &png[at + 8..at + 8 + len]);
            let sum = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(sum, slow_crc32(&png[at + 4..at + 8 + len]), "sum of a part");
            match name {
                b"IHDR" => {
                    size = (
                        u32::from_be_bytes(data[..4].try_into().unwrap()),
                        u32::from_be_bytes(data[4..8].try_into().unwrap()),
                    );
                    assert_eq!(&data[8..], [8, 2, 0, 0, 0]);
                }
                b"IDAT" => packed.extend_from_slice(data),
                b"IEND" => assert!(data.is_empty()),
                other => panic!("a part this writer does not make: {other:?}"),
            }
            names.push(name.to_vec());
            at += 12 + len;
        }
        assert_eq!(
            names,
            [b"IHDR".to_vec(), b"IDAT".to_vec(), b"IEND".to_vec()]
        );

        // The zlib bytes: two bytes of head, stored blocks, the sum.
        assert_eq!(packed[..2], [0x78, 0x01]);
        assert_eq!((u32::from(packed[0]) * 256 + u32::from(packed[1])) % 31, 0);
        let (mut at, mut rows) = (2, Vec::new());
        loop {
            let last = packed[at];
            assert!(last <= 1, "a block that is not a stored one");
            let len = u16::from_le_bytes([packed[at + 1], packed[at + 2]]);
            let turned = u16::from_le_bytes([packed[at + 3], packed[at + 4]]);
            assert_eq!(len, !turned);
            rows.extend_from_slice(&packed[at + 5..at + 5 + len as usize]);
            at += 5 + len as usize;
            if last == 1 {
                break;
            }
        }
        let sum = u32::from_be_bytes(packed[at..at + 4].try_into().unwrap());
        assert_eq!(at + 4, packed.len(), "bytes after the last block");
        let (a, b) = rows.iter().fold((1u64, 0u64), |(a, b), byte| {
            let a = (a + u64::from(*byte)) % 65_521;
            (a, (b + a) % 65_521)
        });
        assert_eq!(u64::from(sum), b << 16 | a, "sum of the rows");

        let line = size.0 as usize * 3 + 1;
        assert_eq!(rows.len(), line * size.1 as usize);
        let mut rgb = Vec::new();
        for row in rows.chunks(line) {
            assert_eq!(row[0], 0, "a row that is filtered");
            rgb.extend_from_slice(&row[1..]);
        }
        (size.0, size.1, rgb)
    }

    /// CRC-32 the slow and plain way, bit by bit as its definition says.
    fn slow_crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for byte in data {
            for bit in 0..8 {
                let one = (crc ^ (u32::from(*byte) >> bit)) & 1 == 1;
                crc >>= 1;
                if one {
                    crc ^= 0xEDB8_8320;
                }
            }
        }
        crc ^ 0xFFFF_FFFF
    }

    #[test]
    fn sums_give_the_known_answers() {
        // The check values that the definitions of the two sums give.
        assert_eq!(crc32(&[b"123456789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082);
        assert_eq!(crc32(&[]), 0);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 1);
        // Long enough to need the cutting down in the middle.
        let long = vec![0xFF; 100_000];
        let (a, b) = long.iter().fold((1u64, 0u64), |(a, b), byte| {
            let a = (a + u64::from(*byte)) % 65_521;
            (a, (b + a) % 65_521)
        });
        assert_eq!(u64::from(adler32(&long)), b << 16 | a);
        assert_eq!(crc32(&[&long]), slow_crc32(&long));
    }

    #[test]
    fn small_picture_is_the_file_another_tool_makes() {
        // Two points by two: red, green, blue, white. The bytes below were
        // made with Python (zlib.compress(rows, 0), zlib.crc32) and opened
        // with Pillow, which showed the four colours.
        let rgb = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
        let want = "89504e470d0a1a0a0000000d4948445200000002000000020802000000fdd49a73\
                    00000019494441547801010e00f1ff00ff000000ff00000000ffffffff1fee05fb\
                    deddec2b0000000049454e44ae426082";
        let hex: String = encode(2, 2, &rgb)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hex, want);
    }

    #[test]
    fn picture_reads_back_point_for_point() {
        // Sizes around the length of one stored block (65,535 bytes).
        for (width, height) in [(1, 1), (3, 5), (150, 145), (150, 146), (1024, 768)] {
            let rgb: Vec<u8> = (0..width * height * 3)
                .map(|i| (i * 7 + i / 251) as u8)
                .collect();
            let png = encode(width, height, &rgb);
            assert_eq!(decode(&png), (width, height, rgb), "{width} x {height}");
        }
    }
}
