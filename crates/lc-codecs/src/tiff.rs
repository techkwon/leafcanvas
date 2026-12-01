use crate::{CodecError, Converted, MAX_BUFFER_BYTES, MAX_DIMENSION, MAX_PIXELS};
use ::tiff::{
    ColorType, TiffError,
    decoder::{Decoder, DecodingResult, Limits},
};
use std::io::{Cursor, Write};

pub(super) fn convert(bytes: &[u8]) -> Result<Converted, CodecError> {
    preflight_directory(bytes)?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = MAX_BUFFER_BYTES;
    limits.intermediate_buffer_size = MAX_BUFFER_BYTES;
    limits.ifd_value_size = 1024 * 1024;
    let mut decoder = Decoder::new(Cursor::new(bytes))
        .map_err(tiff_error)?
        .with_limits(limits);
    let (width, height) = decoder.dimensions().map_err(tiff_error)?;
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 {
        return Err(CodecError::InvalidData);
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION || pixels > MAX_PIXELS {
        return Err(CodecError::LimitExceeded);
    }
    let (color, depth, channels) = match decoder.colortype().map_err(tiff_error)? {
        ColorType::Gray(depth @ (8 | 16)) => (png::ColorType::Grayscale, depth, 1_u64),
        ColorType::GrayA(depth @ (8 | 16)) => (png::ColorType::GrayscaleAlpha, depth, 2),
        ColorType::RGB(depth @ (8 | 16)) => (png::ColorType::Rgb, depth, 3),
        ColorType::RGBA(depth @ (8 | 16)) => (png::ColorType::Rgba, depth, 4),
        _ => return Err(CodecError::DecoderMissing),
    };
    let sample_count = pixels
        .checked_mul(channels)
        .ok_or(CodecError::LimitExceeded)?;
    let raw_size = sample_count
        .checked_mul(u64::from(depth / 8))
        .ok_or(CodecError::LimitExceeded)?;
    if raw_size > MAX_BUFFER_BYTES as u64 {
        return Err(CodecError::LimitExceeded);
    }
    let mut output = BoundedOutput::default();
    let encoded = (|| -> Result<(), CodecError> {
        let mut encoder = png::Encoder::new(&mut output, width, height);
        encoder.set_color(color);
        encoder.set_depth(if depth == 8 {
            png::BitDepth::Eight
        } else {
            png::BitDepth::Sixteen
        });
        let mut writer = encoder.write_header().map_err(png_error)?;
        // Streaming keeps filtered/compressed working buffers bounded by rows,
        // instead of allocating a second full-sized encoded image internally.
        let mut stream = writer
            .stream_writer_with_size(64 * 1024)
            .map_err(png_error)?;
        match decoder.read_image().map_err(tiff_error)? {
            DecodingResult::U8(samples) if depth == 8 && samples.len() as u64 == sample_count => {
                stream.write_all(&samples).map_err(io_error)?;
            }
            DecodingResult::U16(samples) if depth == 16 && samples.len() as u64 == sample_count => {
                // TIFF exposes native-endian samples; PNG requires big-endian.
                let mut row = Vec::new();
                let row_bytes = usize::try_from(u64::from(width) * channels * 2)
                    .map_err(|_| CodecError::LimitExceeded)?;
                row.try_reserve_exact(row_bytes)
                    .map_err(|_| CodecError::LimitExceeded)?;
                for samples in samples.chunks(row_bytes / 2) {
                    row.clear();
                    for sample in samples {
                        row.extend_from_slice(&sample.to_be_bytes());
                    }
                    stream.write_all(&row).map_err(io_error)?;
                }
            }
            _ => return Err(CodecError::InvalidData),
        }
        stream.finish().map_err(png_error)?;
        writer.finish().map_err(png_error)?;
        Ok(())
    })();
    // StreamWriter may wrap an underlying I/O error as ErrorKind::Other.
    // Keep the bounded sink's limit status separate from that error chain.
    if output.limit_exceeded {
        return Err(CodecError::LimitExceeded);
    }
    encoded?;
    Ok(Converted {
        png: output.bytes,
        width,
        height,
    })
}

fn tiff_error(error: TiffError) -> CodecError {
    match error {
        TiffError::LimitsExceeded => CodecError::LimitExceeded,
        TiffError::UnsupportedError(_) => CodecError::DecoderMissing,
        _ => CodecError::InvalidData,
    }
}

fn png_error(error: png::EncodingError) -> CodecError {
    match error {
        png::EncodingError::IoError(error) => io_error(error),
        png::EncodingError::LimitsExceeded => CodecError::LimitExceeded,
        _ => CodecError::InvalidData,
    }
}

fn io_error(error: std::io::Error) -> CodecError {
    if error.kind() == std::io::ErrorKind::OutOfMemory {
        CodecError::LimitExceeded
    } else {
        CodecError::InvalidData
    }
}

#[derive(Default)]
struct BoundedOutput {
    bytes: Vec<u8>,
    limit_exceeded: bool,
}

impl Write for BoundedOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let Some(end) = self
            .bytes
            .len()
            .checked_add(bytes.len())
            .filter(|end| *end <= MAX_BUFFER_BYTES)
        else {
            self.limit_exceeded = true;
            return Err(std::io::Error::from(std::io::ErrorKind::OutOfMemory));
        };
        if end > self.bytes.capacity() {
            // Geometric growth avoids a quadratic sequence of reallocations;
            // reserve_exact prevents Vec's implicit growth beyond the cap.
            let capacity = end
                .max(self.bytes.capacity().saturating_mul(2))
                .min(MAX_BUFFER_BYTES);
            if self
                .bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .is_err()
            {
                self.limit_exceeded = true;
                return Err(std::io::Error::from(std::io::ErrorKind::OutOfMemory));
            }
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// Decoder::new reads the first directory before with_limits can be called.
// Bound directory entries and declared tag sizes before constructing it.
fn preflight_directory(bytes: &[u8]) -> Result<(), CodecError> {
    let little = bytes.get(..2) == Some(b"II");
    let read = |offset: usize, size: usize| -> Result<u64, CodecError> {
        let data = bytes
            .get(offset..offset.checked_add(size).ok_or(CodecError::LimitExceeded)?)
            .ok_or(CodecError::InvalidData)?;
        Ok(if little {
            data.iter()
                .rev()
                .fold(0, |value, byte| (value << 8) | u64::from(*byte))
        } else {
            data.iter()
                .fold(0, |value, byte| (value << 8) | u64::from(*byte))
        })
    };
    let big = read(2, 2)? == 43;
    if big && (read(4, 2)? != 8 || read(6, 2)? != 0) {
        return Err(CodecError::InvalidData);
    }
    let (offset, count_bytes, entry_bytes) = if big {
        (read(8, 8)?, 8, 20)
    } else {
        (read(4, 4)?, 2, 12)
    };
    let offset = usize::try_from(offset).map_err(|_| CodecError::LimitExceeded)?;
    let count = read(offset, count_bytes)?;
    if count > 4096 {
        return Err(CodecError::LimitExceeded);
    }
    let mut total_size = 0_u64;
    let mut dimensions = [None; 2];
    for index in 0..count as usize {
        let start = offset
            .checked_add(count_bytes)
            .and_then(|v| v.checked_add(index * entry_bytes))
            .ok_or(CodecError::LimitExceeded)?;
        let tag = read(start, 2)?;
        let field_type = read(start + 2, 2)?;
        let field_count = read(start + 4, if big { 8 } else { 4 })?;
        // The upstream constructor indexes some required vectors directly.
        // Empty tag values must not reach those constructor paths.
        if field_count == 0 {
            return Err(CodecError::InvalidData);
        }
        let unit = match field_type {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 | 16 | 17 | 18 => 8,
            _ => return Err(CodecError::InvalidData),
        };
        let size = field_count
            .checked_mul(unit)
            .ok_or(CodecError::LimitExceeded)?;
        total_size = total_size
            .checked_add(size)
            .ok_or(CodecError::LimitExceeded)?;
        if size > 1024 * 1024 || total_size > 8 * 1024 * 1024 {
            return Err(CodecError::LimitExceeded);
        }
        let inline_bytes = if big { 8 } else { 4 };
        let value_offset = start + if big { 12 } else { 8 };
        let data_offset = if size > inline_bytes {
            let position = usize::try_from(read(value_offset, inline_bytes as usize)?)
                .map_err(|_| CodecError::LimitExceeded)?;
            let end = position
                .checked_add(size as usize)
                .ok_or(CodecError::LimitExceeded)?;
            bytes.get(position..end).ok_or(CodecError::InvalidData)?;
            position
        } else {
            value_offset
        };
        if matches!(tag, 256 | 257 | 277 | 284 | 322 | 323) {
            if field_count != 1 || !matches!(field_type, 3 | 4 | 16) {
                return Err(CodecError::InvalidData);
            }
            let value = read(data_offset, unit as usize)?;
            match tag {
                256 | 257 | 322 | 323 => {
                    if value == 0 {
                        return Err(CodecError::InvalidData);
                    }
                    if value > u64::from(MAX_DIMENSION) {
                        return Err(CodecError::LimitExceeded);
                    }
                    if tag == 256 || tag == 257 {
                        dimensions[(tag - 256) as usize] = Some(value);
                    }
                }
                277 if value > 4 => return Err(CodecError::DecoderMissing),
                // tiff 0.10 reads only the first plane; refuse an incomplete PNG.
                284 if value == 2 => return Err(CodecError::DecoderMissing),
                _ => {}
            }
        }
    }
    if let [Some(width), Some(height)] = dimensions
        && width * height > MAX_PIXELS
    {
        return Err(CodecError::LimitExceeded);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::Cache;
    use std::sync::Arc;

    // Own uncompressed, single-strip TIFF fixture; no document/sample content.
    fn authored_tiff(width: u32, height: u32, depth: u16, channels: u16, pixels: &[u8]) -> Vec<u8> {
        let count = 10_u16;
        let bits_offset = 8 + 2 + u32::from(count) * 12 + 4;
        let extra_bits = if channels > 1 {
            u32::from(channels) * 2
        } else {
            0
        };
        let pixels_offset = bits_offset + extra_bits;
        let mut output = b"II\x2a\0\x08\0\0\0".to_vec();
        output.extend_from_slice(&count.to_le_bytes());
        for (tag, field_type, number, value) in [
            (256_u16, 4_u16, 1_u32, width),
            (257, 4, 1, height),
            (
                258,
                3,
                u32::from(channels),
                if channels > 1 {
                    bits_offset
                } else {
                    u32::from(depth)
                },
            ),
            (259, 3, 1, 1),
            (262, 3, 1, if channels == 1 { 1 } else { 2 }),
            (273, 4, 1, pixels_offset),
            (277, 3, 1, u32::from(channels)),
            (278, 4, 1, height),
            (279, 4, 1, pixels.len() as u32),
            (284, 3, 1, 1),
        ] {
            output.extend_from_slice(&tag.to_le_bytes());
            output.extend_from_slice(&field_type.to_le_bytes());
            output.extend_from_slice(&number.to_le_bytes());
            output.extend_from_slice(&value.to_le_bytes());
        }
        output.extend_from_slice(&0_u32.to_le_bytes());
        if channels > 1 {
            for _ in 0..channels {
                output.extend_from_slice(&depth.to_le_bytes());
            }
        }
        output.extend_from_slice(pixels);
        output
    }

    fn png_pixels(converted: &Converted) -> (png::OutputInfo, Vec<u8>) {
        let mut decoder = png::Decoder::new(Cursor::new(&converted.png))
            .read_info()
            .unwrap();
        let mut buffer = vec![0; decoder.output_buffer_size().unwrap()];
        let info = decoder.next_frame(&mut buffer).unwrap();
        buffer.truncate(info.buffer_size());
        (info, buffer)
    }

    #[test]
    fn authored_rgb_tiff_converts_dimensions_and_exact_pixels() {
        let pixels = [255, 0, 0, 0, 255, 0, 0, 0, 255, 12, 34, 56];
        let source = authored_tiff(2, 2, 8, 3, &pixels);
        let converted = crate::convert(&source).unwrap();
        assert_eq!((converted.width, converted.height), (2, 2));
        assert!(converted.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let (info, output) = png_pixels(&converted);
        assert_eq!((info.width, info.height), (2, 2));
        assert_eq!(info.color_type, png::ColorType::Rgb);
        assert_eq!(output, pixels);
    }

    #[test]
    fn grayscale_and_sixteen_bit_samples_keep_their_values() {
        for channels in [1, 3] {
            let samples: Vec<u16> = (0..2 * channels).map(|n| 1000 + n * 7000).collect();
            let little: Vec<_> = samples.iter().flat_map(|n| n.to_le_bytes()).collect();
            let expected: Vec<_> = samples.iter().flat_map(|n| n.to_be_bytes()).collect();
            let converted = crate::convert(&authored_tiff(2, 1, 16, channels, &little)).unwrap();
            let (info, output) = png_pixels(&converted);
            assert_eq!(info.bit_depth, png::BitDepth::Sixteen);
            assert_eq!(output, expected);
        }
        let converted = crate::convert(&authored_tiff(2, 1, 8, 1, &[0, 255])).unwrap();
        assert_eq!(png_pixels(&converted).1, [0, 255]);
    }

    #[test]
    fn limits_are_checked_before_allocating_or_reading_pixel_data() {
        for (width, height, depth, channels) in [
            (MAX_DIMENSION + 1, 1, 8, 3),
            (1, MAX_DIMENSION + 1, 8, 3),
            (4097, 4096, 8, 3),
            (4096, 4096, 16, 3),
        ] {
            let source = authored_tiff(width, height, depth, channels, &[]);
            assert_eq!(
                crate::convert(&source).unwrap_err(),
                CodecError::LimitExceeded
            );
        }
        let zero = authored_tiff(0, 1, 8, 3, &[]);
        assert!(crate::convert(&zero).is_err());
    }

    #[test]
    fn truncated_tiffs_are_errors_without_panics() {
        let source = authored_tiff(2, 2, 8, 3, &[255; 12]);
        for length in 4..source.len() {
            assert!(crate::convert(&source[..length]).is_err());
        }
        let mut source = source;
        // Declared IFD count is capped before the decoder sees it.
        source[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
        assert_eq!(
            crate::convert(&source).unwrap_err(),
            CodecError::LimitExceeded
        );
    }

    #[test]
    fn malformed_tag_vectors_and_mutated_valid_headers_never_panic() {
        let source = authored_tiff(2, 2, 8, 3, &[255; 12]);
        for offset in 0..source.len() {
            for byte in [0, 255] {
                let mut mutated = source.clone();
                mutated[offset] = byte;
                let _ = crate::convert(&mutated);
            }
        }
        let mut empty_format = source;
        empty_format[10..12].copy_from_slice(&339_u16.to_le_bytes());
        empty_format[12..14].copy_from_slice(&3_u16.to_le_bytes());
        empty_format[14..18].copy_from_slice(&0_u32.to_le_bytes());
        assert_eq!(
            crate::convert(&empty_format).unwrap_err(),
            CodecError::InvalidData
        );
    }

    #[test]
    fn identical_content_reuses_arc_and_a_hit_refreshes_lru_order() {
        let first = authored_tiff(1, 1, 8, 3, &[1, 2, 3]);
        let second = authored_tiff(1, 1, 8, 3, &[4, 5, 6]);
        let mut cache = Cache::default();
        let a = cache.convert(&first).unwrap();
        let b = cache.convert(&first.clone()).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        cache.convert(&second).unwrap();
        cache.convert(&first).unwrap();
        assert_eq!(cache.entries.len(), 2);
        let last = cache.entries.back().unwrap();
        assert!(Arc::ptr_eq(&a, &last.1));
    }

    #[test]
    fn output_writer_rejects_limit_before_copying() {
        let mut output = BoundedOutput::default();
        let error = output.write(&vec![0; MAX_BUFFER_BYTES + 1]).unwrap_err();
        assert_eq!(io_error(error), CodecError::LimitExceeded);
        assert_eq!(output.bytes.capacity(), 0);
    }
}
