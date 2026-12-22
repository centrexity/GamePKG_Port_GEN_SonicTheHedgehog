// Decompressors for the three formats Sonic 1 uses:
// Nemesis (tile art), Kosinski (16x16 blocks, layouts and
// other data; moduled variant for art), and Enigma (plane
// mappings / 16x16 block mappings).
//
// Original Rust implementations from the documented format
// specifications. All three return the decompressed bytes
// plus the number of input bytes consumed, so callers can
// chain data the way the ROM layout does. Malformed input
// returns an error string instead of panicking: the guest
// must never abort on ROM data it does not recognise.
//
// Verification status: all three formats were validated
// against real REV00 ROM streams during ROM binding
// (2026-12-21, see PLAN.md binding record). Two corrections
// from that validation: Kosinski fetches the next descriptor
// word immediately after extracting the 16th bit, before that
// bit's data bytes; Enigma uses a variable-length packet
// prefix (00/01/100/101/110/111), not a fixed 2-bit mode.

// ----------------------------------------------------------------
// Nemesis
//
// Header: big-endian u16; bit 15 = XOR mode, bits 14-0 =
// number of 8x8 tiles. Output is tiles * 32 bytes of 4bpp
// art, produced as a stream of palette-index nibbles packed
// high-nibble first.
//
// Code table: groups of entries per palette index. A byte
// 0x80|index starts a group for that palette index; 0xFF
// ends the table. Each entry is two bytes: 0RRRLLLL (repeat
// count-1 in bits 6-4, code length in bits 3-0, 1-8) and
// the code value right-aligned in a byte. Codes are prefix
// codes read MSB-first from the bitstream; the code 111111
// is reserved and introduces inline data: 111111 RRR PPPP
// (repeat count-1, palette index), 13 bits total.
//
// XOR mode: each output row of 8 nibbles is XORed with the
// previous row (the first row XORs against zero), across
// the whole stream.

pub fn nemesis_decompress(input: &[u8]) -> Result<(Vec<u8>, usize), &'static str> {
    if input.len() < 2 {
        return Err("nemesis: input too short");
    }
    let header = ((input[0] as u16) << 8) | (input[1] as u16);
    let xor_mode = header & 0x8000 != 0;
    let tiles = (header & 0x7FFF) as usize;
    let total_nibbles = tiles * 64;

    // Build the 256-entry lookup keyed by the next 8 stream
    // bits: (code length, repeat count-1, palette index).
    // Entries with length 0 are unassigned.
    let mut lut_len = [0u8; 256];
    let mut lut_repeat = [0u8; 256];
    let mut lut_palette = [0u8; 256];
    let mut pos: usize = 2;
    let mut palette: u8 = 0;
    loop {
        if pos >= input.len() {
            return Err("nemesis: code table overruns input");
        }
        let byte = input[pos];
        pos = pos + 1;
        if byte == 0xFF {
            break;
        }
        if byte & 0x80 != 0 {
            palette = byte & 0x0F;
            continue;
        }
        let repeat = (byte >> 4) & 0x07;
        let code_len = byte & 0x0F;
        if code_len == 0 || code_len > 8 {
            return Err("nemesis: bad code length");
        }
        if pos >= input.len() {
            return Err("nemesis: code table overruns input");
        }
        let code = input[pos] as usize;
        pos = pos + 1;
        let shift = 8 - code_len;
        let base = code << shift;
        let span = 1usize << shift;
        let mut i: usize = 0;
        while i < span {
            lut_len[base + i] = code_len;
            lut_repeat[base + i] = repeat;
            lut_palette[base + i] = palette;
            i = i + 1;
        }
    }

    let mut out: Vec<u8> = Vec::with_capacity(tiles * 32);
    let mut reader = BitReaderMsb::new(input, pos);
    let mut nibbles_done: usize = 0;
    let mut row: u32 = 0; // current 8-nibble row being built
    let mut row_nibbles: usize = 0;
    let mut prev_row: u32 = 0;
    while nibbles_done < total_nibbles {
        let peek = reader.peek_bits(8)?;
        let (repeat, index) = if peek >> 2 == 0x3F {
            // Inline data: 111111 RRR PPPP.
            reader.skip_bits(6)?;
            let data = reader.read_bits(7)?;
            (((data >> 4) & 0x07) as usize, (data & 0x0F) as u8)
        } else {
            let len = lut_len[peek as usize];
            if len == 0 {
                return Err("nemesis: unassigned code in stream");
            }
            reader.skip_bits(len as usize)?;
            (
                lut_repeat[peek as usize] as usize,
                lut_palette[peek as usize],
            )
        };
        let mut r: usize = 0;
        while r <= repeat {
            row = (row << 4) | (index as u32);
            row_nibbles = row_nibbles + 1;
            nibbles_done = nibbles_done + 1;
            if row_nibbles == 8 {
                let emit = if xor_mode { row ^ prev_row } else { row };
                prev_row = emit;
                out.push((emit >> 24) as u8);
                out.push((emit >> 16) as u8);
                out.push((emit >> 8) as u8);
                out.push(emit as u8);
                row = 0;
                row_nibbles = 0;
            }
            if nibbles_done >= total_nibbles {
                break;
            }
            r = r + 1;
        }
    }
    Ok((out, reader.byte_pos()))
}

// ----------------------------------------------------------------
// Kosinski
//
// LZSS with 16-bit little-endian descriptor words consumed
// LSB-first, interleaved with the data bytes. No header;
// the stream ends at a terminator match.
//   bit 1:        literal byte
//   bits 0,1:     separate match: bytes Low, High;
//                 distance = 0x2000 - (((High & 0xF8) << 5) | Low)
//                 count = (High & 7) + 2; when (High & 7) == 0
//                 a third byte n follows: n == 0 ends the
//                 stream, n == 1 is a no-op, otherwise
//                 count = n + 1
//   bits 0,0,cc:  inline match: count = cc + 2 (2-5), one
//                 byte b: distance = 0x100 - b

pub fn kosinski_decompress(input: &[u8]) -> Result<(Vec<u8>, usize), &'static str> {
    let mut out: Vec<u8> = Vec::new();
    let consumed = kosinski_into(input, &mut out)?;
    Ok((out, consumed))
}

fn kosinski_into(input: &[u8], out: &mut Vec<u8>) -> Result<usize, &'static str> {
    let mut pos: usize = 0;
    let mut descriptor: u16 = 0;
    let mut bits_left: u32 = 0;
    loop {
        let bit = next_descriptor_bit(input, &mut pos, &mut descriptor, &mut bits_left)?;
        if bit == 1 {
            if pos >= input.len() {
                return Err("kosinski: literal overruns input");
            }
            out.push(input[pos]);
            pos = pos + 1;
            continue;
        }
        let bit2 = next_descriptor_bit(input, &mut pos, &mut descriptor, &mut bits_left)?;
        if bit2 == 1 {
            // Separate match.
            if pos + 1 >= input.len() {
                return Err("kosinski: match overruns input");
            }
            let low = input[pos] as usize;
            let high = input[pos + 1] as usize;
            pos = pos + 2;
            let distance = 0x2000 - (((high & 0xF8) << 5) | low);
            let count_field = high & 0x07;
            if count_field == 0 {
                if pos >= input.len() {
                    return Err("kosinski: match overruns input");
                }
                let n = input[pos] as usize;
                pos = pos + 1;
                if n == 0 {
                    return Ok(pos);
                }
                if n == 1 {
                    continue;
                }
                copy_match(out, distance, n + 1)?;
            } else {
                copy_match(out, distance, count_field + 2)?;
            }
        } else {
            // Inline match.
            let c1 = next_descriptor_bit(input, &mut pos, &mut descriptor, &mut bits_left)?;
            let c0 = next_descriptor_bit(input, &mut pos, &mut descriptor, &mut bits_left)?;
            let count = ((c1 << 1) | c0) as usize + 2;
            if pos >= input.len() {
                return Err("kosinski: match overruns input");
            }
            let distance = 0x100 - (input[pos] as usize);
            pos = pos + 1;
            copy_match(out, distance, count)?;
        }
    }
}

fn next_descriptor_bit(
    input: &[u8],
    pos: &mut usize,
    descriptor: &mut u16,
    bits_left: &mut u32,
) -> Result<u32, &'static str> {
    if *bits_left == 0 {
        // First descriptor word.
        if *pos + 1 >= input.len() {
            return Err("kosinski: descriptor overruns input");
        }
        *descriptor = (input[*pos] as u16) | ((input[*pos + 1] as u16) << 8);
        *pos = *pos + 2;
        *bits_left = 16;
    }
    let bit = (*descriptor & 1) as u32;
    *descriptor = *descriptor >> 1;
    *bits_left = *bits_left - 1;
    if *bits_left == 0 {
        // Real KosDec quirk (validated on ROM streams): the
        // next descriptor is fetched immediately after
        // extracting the 16th bit, BEFORE that bit's data
        // bytes. Stream order is therefore: descriptor, data
        // for bits 1-15, next descriptor, data for bit 16,
        // data for bits 1-15 of the new descriptor, ...
        // If the input ends exactly here (no padding), keep a
        // zero descriptor so a terminator bit still succeeds;
        // any further data read errors on its own bounds.
        if *pos + 1 < input.len() {
            *descriptor = (input[*pos] as u16) | ((input[*pos + 1] as u16) << 8);
            *pos = *pos + 2;
        } else {
            *descriptor = 0;
        }
        *bits_left = 16;
    }
    Ok(bit)
}

fn copy_match(out: &mut Vec<u8>, distance: usize, count: usize) -> Result<(), &'static str> {
    if distance == 0 || distance > out.len() {
        return Err("kosinski: match distance before output start");
    }
    let mut i: usize = 0;
    while i < count {
        let byte = out[out.len() - distance];
        out.push(byte);
        i = i + 1;
    }
    Ok(())
}

// Kosinski moduled: a big-endian u16 total decompressed
// size, then a sequence of Kosinski streams each producing
// up to 0x1000 bytes (the last produces the remainder), each
// stream padded to an even input offset. The game decompresses
// one module at a time into a RAM buffer and DMAs it to VRAM.
pub fn kosinski_moduled_decompress(input: &[u8]) -> Result<(Vec<u8>, usize), &'static str> {
    if input.len() < 2 {
        return Err("kosinski moduled: input too short");
    }
    let total = (((input[0] as usize) << 8) | (input[1] as usize)) as usize;
    let mut out: Vec<u8> = Vec::with_capacity(total);
    let mut pos: usize = 2;
    while out.len() < total {
        let module_target = core::cmp::min(out.len() + 0x1000, total);
        let mut module: Vec<u8> = Vec::new();
        let consumed = kosinski_into(&input[pos..], &mut module)?;
        if out.len() + module.len() > total {
            return Err("kosinski moduled: module overruns declared size");
        }
        if out.len() + module.len() < module_target && out.len() + module.len() < total {
            return Err("kosinski moduled: module underruns declared size");
        }
        out.extend_from_slice(&module);
        pos = pos + consumed;
        if pos % 2 != 0 {
            pos = pos + 1;
        }
    }
    Ok((out, pos))
}

// ----------------------------------------------------------------
// Enigma
//
// Word-oriented RLE for VDP name-table data. Header:
//   byte 0: packet_length (bits in an inline value's low part)
//   byte 1: flag mask 000PCCHV - which of the priority,
//           palette (2 bits), h-flip, v-flip bits are present
//           in inline values
//   word:   incrementing value (big-endian)
//   word:   common value (big-endian)
// The starting art tile (supplied by the caller, as the
// original routine takes it in d0) is added to the
// incrementing/common values and to every inline value.
//
// Bitstream is MSB-first. Each packet has a variable-length
// prefix followed by a 4-bit count (validated on real ROM
// Blk16 / special-stage / screen-map streams):
//   00  + count: output the incrementing value count+1
//                times, incrementing after each output
//                (it persists across packets)
//   01  + count: output the common value count+1 times
// (Mode order proven 2026-12-21 against the MAME capture
// RAM copy of the decoded Sega map at $FF0000: 01-packets
// produce the repeated background tile 19, 00-packets the
// sequential logo tiles 20,21,22,... The reverse order
// garbles every Enigma stream: Blk16, screen maps, SS.)
//   100 + count: read one inline value, output count+1 times
//   101 + count: read one inline value, output count+1
//                times incrementing each output
//   110 + count: read one inline value, output count+1
//                times decrementing each output
//   111 + count: read and output count+1 inline values;
//                count 15 terminates the stream
// An inline value is the flag bits selected by the mask (in
// P, C, C, H, V order) followed by packet_length low bits.
//
// Output is big-endian words.

pub fn enigma_decompress(
    input: &[u8],
    starting_tile: u16,
) -> Result<(Vec<u8>, usize), &'static str> {
    if input.len() < 6 {
        return Err("enigma: input too short");
    }
    let packet_length = input[0] as usize;
    if packet_length > 16 {
        return Err("enigma: bad packet length");
    }
    let flag_mask = input[1] & 0x1F;
    let mut incrementing =
        ((((input[2] as u16) << 8) | (input[3] as u16)).wrapping_add(starting_tile)) as u16;
    let common =
        ((((input[4] as u16) << 8) | (input[5] as u16)).wrapping_add(starting_tile)) as u16;

    let mut out: Vec<u8> = Vec::new();
    let mut reader = BitReaderMsb::new(input, 6);
    loop {
        if reader.exhausted() {
            return Err("enigma: stream ends without terminator");
        }
        if out.len() > 0x40000 {
            return Err("enigma: output too large");
        }
        let first = reader.read_bits(1)?;
        if first == 0 {
            let mode = reader.read_bits(1)?;
            let count = reader.read_bits(4)? as usize;
            if mode == 0 {
                // 00: incrementing value.
                let mut i: usize = 0;
                while i <= count {
                    push_word(&mut out, incrementing);
                    incrementing = incrementing.wrapping_add(1);
                    i = i + 1;
                }
            } else {
                // 01: common value.
                let mut i: usize = 0;
                while i <= count {
                    push_word(&mut out, common);
                    i = i + 1;
                }
            }
            continue;
        }
        let mode = reader.read_bits(2)?;
        let count = reader.read_bits(4)? as usize;
        match mode {
            0 => {
                // 100: inline value repeated.
                let value = enigma_inline_value(&mut reader, flag_mask, packet_length)?
                    .wrapping_add(starting_tile);
                let mut i: usize = 0;
                while i <= count {
                    push_word(&mut out, value);
                    i = i + 1;
                }
            }
            1 => {
                // 101: inline value incrementing.
                let value = enigma_inline_value(&mut reader, flag_mask, packet_length)?
                    .wrapping_add(starting_tile);
                let mut i: usize = 0;
                while i <= count {
                    push_word(&mut out, value.wrapping_add(i as u16));
                    i = i + 1;
                }
            }
            2 => {
                // 110: inline value decrementing.
                let value = enigma_inline_value(&mut reader, flag_mask, packet_length)?
                    .wrapping_add(starting_tile);
                let mut i: usize = 0;
                while i <= count {
                    push_word(&mut out, value.wrapping_sub(i as u16));
                    i = i + 1;
                }
            }
            _ => {
                // 111: inline sequence; count 15 terminates.
                if count == 15 {
                    break;
                }
                let mut i: usize = 0;
                while i <= count {
                    let value = enigma_inline_value(&mut reader, flag_mask, packet_length)?
                        .wrapping_add(starting_tile);
                    push_word(&mut out, value);
                    i = i + 1;
                }
            }
        }
    }
    Ok((out, reader.byte_pos()))
}

fn enigma_inline_value(
    reader: &mut BitReaderMsb,
    flag_mask: u8,
    packet_length: usize,
) -> Result<u16, &'static str> {
    let mut value: u16 = 0;
    // Flag bits in P, C, C, H, V order map to value bits
    // 15, 14, 13, 12, 11.
    let mut flag: usize = 0;
    while flag < 5 {
        let mask_bit = 1u8 << (4 - flag);
        if flag_mask & mask_bit != 0 {
            let bit = reader.read_bits(1)? as u16;
            value = value | (bit << (15 - flag));
        }
        flag = flag + 1;
    }
    let low = reader.read_bits(packet_length)? as u16;
    Ok(value | low)
}

fn push_word(out: &mut Vec<u8>, word: u16) {
    out.push((word >> 8) as u8);
    out.push((word & 0xFF) as u8);
}

// MSB-first bit reader over a byte slice.
struct BitReaderMsb<'a> {
    input: &'a [u8],
    pos: usize,     // next byte to load
    bit_buf: u32,   // pending bits, right-aligned
    bit_count: usize,
}

impl<'a> BitReaderMsb<'a> {
    fn new(input: &'a [u8], pos: usize) -> BitReaderMsb<'a> {
        BitReaderMsb {
            input: input,
            pos: pos,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn fill(&mut self, need: usize) -> Result<(), &'static str> {
        while self.bit_count < need {
            // Zero-pad past the end: ROM streams are padded,
            // and Nemesis peeks a full byte even for the
            // final short code. Callers that must not run
            // past the end check exhausted() first.
            let byte = if self.pos < self.input.len() {
                let b = self.input[self.pos];
                self.pos = self.pos + 1;
                b
            } else {
                0
            };
            self.bit_buf = (self.bit_buf << 8) | (byte as u32);
            self.bit_count = self.bit_count + 8;
        }
        Ok(())
    }

    fn exhausted(&self) -> bool {
        self.pos >= self.input.len() && self.bit_count == 0
    }

    fn peek_bits(&mut self, count: usize) -> Result<u32, &'static str> {
        self.fill(count)?;
        Ok((self.bit_buf >> (self.bit_count - count)) & ((1u32 << count) - 1))
    }

    fn skip_bits(&mut self, count: usize) -> Result<(), &'static str> {
        self.fill(count)?;
        self.bit_count = self.bit_count - count;
        if self.bit_count == 0 {
            self.bit_buf = 0;
        } else {
            self.bit_buf = self.bit_buf & ((1u32 << self.bit_count) - 1);
        }
        Ok(())
    }

    fn read_bits(&mut self, count: usize) -> Result<u32, &'static str> {
        if count == 0 {
            return Ok(0);
        }
        let value = self.peek_bits(count)?;
        self.skip_bits(count)?;
        Ok(value)
    }

    // Input bytes consumed, counting a partially used final
    // byte as consumed.
    fn byte_pos(&self) -> usize {
        self.pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hand-built Nemesis stream: 1 tile, code table with
    // palette 1 run-of-8 code "0" (1 bit), palette 2
    // run-of-1 code "10" (2 bits). Stream: eight rows of
    // [1x8] via code 0 repeated... one code emits 8 nibbles
    // (a full row), so 8 codes of "0" = 8 zero bits = 1 byte.
    #[test]
    fn nemesis_table_codes() {
        let mut input: Vec<u8> = Vec::new();
        input.extend_from_slice(&[0x00, 0x01]); // 1 tile, no XOR
        input.push(0x81); // palette 1 group
        input.push(0x71); // repeat 7 (+1=8), code length 1
        input.push(0x00); // code 0
        input.push(0x82); // palette 2 group
        input.push(0x02); // repeat 0, code length 2
        input.push(0x02); // code 10b
        input.push(0xFF); // end of table
        input.push(0x00); // eight "0" codes
        let (out, _consumed) = nemesis_decompress(&input).expect("decodes");
        assert_eq!(out.len(), 32);
        let mut i: usize = 0;
        while i < 32 {
            assert_eq!(out[i], 0x11);
            i = i + 1;
        }
    }

    #[test]
    fn nemesis_inline_and_xor() {
        // 1 tile, XOR mode, empty code table; every run is
        // inline: 111111 RRR PPPP. Row 0: index 5 x8
        // (repeat 7). Rows 1-7: index 0 x8, which XORs back
        // to the previous row each time, alternating
        // 0x55.. / 0x00...
        let mut bits: Vec<u8> = Vec::new();
        let mut acc: u32 = 0;
        let mut acc_bits: usize = 0;
        let push = |value: u32, count: usize, bits: &mut Vec<u8>, acc: &mut u32, acc_bits: &mut usize| {
            *acc = (*acc << count) | value;
            *acc_bits = *acc_bits + count;
            while *acc_bits >= 8 {
                let shift = *acc_bits - 8;
                bits.push((*acc >> shift) as u8);
                *acc = *acc & ((1u32 << shift) - 1);
                *acc_bits = shift;
            }
        };
        // Inline run: 111111 111 0101 (repeat 7, index 5).
        push(0b111111_111_0101, 13, &mut bits, &mut acc, &mut acc_bits);
        let mut r: usize = 0;
        while r < 7 {
            push(0b111111_111_0101, 13, &mut bits, &mut acc, &mut acc_bits);
            r = r + 1;
        }
        if acc_bits > 0 {
            bits.push((acc << (8 - acc_bits)) as u8);
        }
        let mut input: Vec<u8> = Vec::new();
        input.extend_from_slice(&[0x80, 0x01]); // XOR mode, 1 tile
        input.push(0xFF); // empty table
        input.extend_from_slice(&bits);
        let (out, _consumed) = nemesis_decompress(&input).expect("decodes");
        assert_eq!(out.len(), 32);
        assert_eq!(&out[0..4], &[0x55, 0x55, 0x55, 0x55]);
        assert_eq!(&out[4..8], &[0x00, 0x00, 0x00, 0x00]);
        assert_eq!(&out[8..12], &[0x55, 0x55, 0x55, 0x55]);
        assert_eq!(&out[12..16], &[0x00, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn nemesis_rejects_garbage() {
        assert!(nemesis_decompress(&[0x00]).is_err());
        assert!(nemesis_decompress(&[0x00, 0x01, 0x81, 0x71]).is_err());
        // Unassigned code: table has only code 0, stream is
        // all ones but not the inline marker pattern at a
        // code boundary... 0xFF peek is the inline marker, so
        // use a stream starting 0100... with no table entries.
        assert!(nemesis_decompress(&[0x00, 0x01, 0xFF, 0x40, 0x00]).is_err());
    }

    // Build a Kosinski stream from descriptor bits + data
    // bytes interleaved the way the format stores them:
    // descriptor words are emitted when 16 bits accumulate,
    // but data bytes follow the descriptor word that was
    // current when they were written. For these tests the
    // streams are short enough to hand-assemble.
    #[test]
    fn kosinski_literals_and_inline_match() {
        // Descriptor bits (LSB first): 1,1,1,1 (four literals
        // "ABCD"), then 0,0,1,1 (inline match count 5),
        // then 0,1 (separate match = terminator with count
        // byte 0).
        // Bits: positions 0-3 = 1, 4-5 = 0, 6-7 = 1,
        // 8 = 0, 9 = 1. Descriptor LE word = 0b10_110000_1111
        // = bits set: 0,1,2,3,6,7,9 => 0x02CF.
        let input: [u8; 10] = [
            0xCF, 0x02, // descriptor
            b'A', b'B', b'C', b'D',
            0xFC, // inline distance byte: 0x100-0xFC = 4 back
            0x00, 0x00, // separate match low/high (count field 0)
            0x00, // terminator count byte
        ];
        let (out, consumed) = kosinski_decompress(&input).expect("decodes");
        assert_eq!(&out, b"ABCDABCDA");
        assert_eq!(consumed, 10);
    }

    #[test]
    fn kosinski_separate_match_and_long_count() {
        // Literals "AB", separate match distance 2 count 9
        // (count field 7), separate match distance 2 with
        // long count byte 20 (count 21), terminator.
        // Descriptor bits: 1,1, 0,1, 0,1, 0,1 => bits
        // 0,1,3,5,7 set => 0x00AB.
        // Separate match encoding: distance 2 =>
        // ((High & 0xF8) << 5) | Low = 0x2000 - 2 = 0x1FFE
        // => Low = 0xFE, High = 0xFF for count field 7;
        // High = 0xF8 for long count.
        let input: [u8; 13] = [
            0xAB, 0x00, b'A', b'B', 0xFE, 0xFF, 0xFE, 0xF8, 20, 0x00, 0x00, 0x00, 0,
        ];
        let (out, _consumed) = kosinski_decompress(&input).expect("decodes");
        assert_eq!(out.len(), 2 + 9 + 21);
        let mut i: usize = 0;
        while i < out.len() {
            assert_eq!(out[i], if i % 2 == 0 { b'A' } else { b'B' });
            i = i + 1;
        }
    }

    #[test]
    fn kosinski_descriptor_reload_interleaving() {
        // Real-stream quirk: the next descriptor word is
        // fetched immediately after extracting the 16th bit,
        // before that bit's data byte. Sixteen literals
        // A..P (descriptor 1 = 0xFFFF), then terminator bits
        // 0,1 in descriptor 2. Stream order: desc1, data for
        // bits 1-15 (A..O), desc2, data for bit 16 (P),
        // terminator match bytes.
        let mut input: Vec<u8> = Vec::new();
        input.extend_from_slice(&[0xFF, 0xFF]); // descriptor 1
        input.extend_from_slice(b"ABCDEFGHIJKLMNO"); // bits 1-15
        input.extend_from_slice(&[0x02, 0x00]); // descriptor 2: bits 0,1
        input.push(b'P'); // bit 16 data, after descriptor 2
        input.extend_from_slice(&[0x00, 0x00, 0x00]); // terminator
        let (out, consumed) = kosinski_decompress(&input).expect("decodes");
        assert_eq!(&out, b"ABCDEFGHIJKLMNOP");
        assert_eq!(consumed, input.len());
    }

    #[test]
    fn kosinski_moduled_framing() {
        // Total 8 bytes, one module (under the 0x1000 module
        // size): eight literals + terminator. Descriptor
        // bits: eight 1s, then 0,1 => 0x02FF.
        let mut input: Vec<u8> = Vec::new();
        input.extend_from_slice(&[0x00, 0x08]);
        input.extend_from_slice(&[0xFF, 0x02]);
        input.extend_from_slice(b"ABCDEFGH");
        input.extend_from_slice(&[0x00, 0x00, 0x00]);
        let (out, _consumed) = kosinski_moduled_decompress(&input).expect("decodes");
        assert_eq!(&out, b"ABCDEFGH");
        // Declared size larger than the module produces:
        // error, not a hang.
        let mut bad: Vec<u8> = Vec::new();
        bad.extend_from_slice(&[0x10, 0x04]);
        bad.extend_from_slice(&input[2..]);
        assert!(kosinski_moduled_decompress(&bad).is_err());
    }

    #[test]
    fn kosinski_rejects_bad_distance() {
        // Inline match with empty output.
        // Bits: 0,0,0,0 then distance byte.
        let input: [u8; 3] = [0x00, 0x00, 0x01];
        assert!(kosinski_decompress(&input).is_err());
    }

    // Enigma stream builder for tests: MSB-first bit writer.
    struct BitWriter {
        bytes: Vec<u8>,
        acc: u32,
        acc_bits: usize,
    }

    impl BitWriter {
        fn new() -> BitWriter {
            BitWriter {
                bytes: Vec::new(),
                acc: 0,
                acc_bits: 0,
            }
        }
        fn push(&mut self, value: u32, count: usize) {
            self.acc = (self.acc << count) | value;
            self.acc_bits = self.acc_bits + count;
            while self.acc_bits >= 8 {
                let shift = self.acc_bits - 8;
                self.bytes.push((self.acc >> shift) as u8);
                self.acc = self.acc & ((1u32 << shift) - 1);
                self.acc_bits = shift;
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.acc_bits > 0 {
                self.bytes.push((self.acc << (8 - self.acc_bits)) as u8);
            }
            self.bytes
        }
    }

    #[test]
    fn enigma_all_modes() {
        // packet_length 11, flag mask P|C|C (0x1C),
        // incrementing 0x0100, common 0x0020, starting tile
        // 0x0005. Variable-length prefixes per the corrected
        // format (validated on real ROM streams).
        let mut input: Vec<u8> = Vec::new();
        input.push(11);
        input.push(0x1C);
        input.extend_from_slice(&[0x01, 0x00]); // incrementing
        input.extend_from_slice(&[0x00, 0x20]); // common
        let mut w = BitWriter::new();
        // 00 count 1: incrementing x2 -> 0x0105, 0x0106.
        w.push(0b00, 2);
        w.push(1, 4);
        // 01 count 2: common x3 -> 0x0025 x3.
        w.push(0b01, 2);
        w.push(2, 4);
        // 100 count 0: inline once. Flags P=1,C=10,
        // low bits 0x123 -> 0x8000|0x4000|0x0123 + 5.
        w.push(0b100, 3);
        w.push(0, 4);
        w.push(1, 1); // P
        w.push(1, 1); // C high
        w.push(0, 1); // C low
        w.push(0x123, 11);
        // 101 count 1: inline incrementing, flags 0,
        // low 0x001 -> 0x0006, 0x0007.
        w.push(0b101, 3);
        w.push(1, 4);
        w.push(0, 3);
        w.push(0x001, 11);
        // 110 count 1: inline decrementing, flags 0,
        // low 0x010 -> 0x0015, 0x0014.
        w.push(0b110, 3);
        w.push(1, 4);
        w.push(0, 3);
        w.push(0x010, 11);
        // 111 count 1: two inline values, flags all 0,
        // low 0x002 and 0x003 -> 0x0007, 0x0008.
        w.push(0b111, 3);
        w.push(1, 4);
        w.push(0, 3);
        w.push(0x002, 11);
        w.push(0, 3);
        w.push(0x003, 11);
        // Terminator: 111 count 15.
        w.push(0b111, 3);
        w.push(15, 4);
        input.extend_from_slice(&w.finish());
        let (out, _consumed) = enigma_decompress(&input, 0x0005).expect("decodes");
        let words: [u16; 12] = [
            0x0105, 0x0106, 0x0025, 0x0025, 0x0025, 0xC128, 0x0006, 0x0007,
            0x0015, 0x0014, 0x0007, 0x0008,
        ];
        assert_eq!(out.len(), words.len() * 2);
        let mut i: usize = 0;
        while i < words.len() {
            let got = ((out[i * 2] as u16) << 8) | (out[i * 2 + 1] as u16);
            assert_eq!(got, words[i]);
            i = i + 1;
        }
    }

    #[test]
    fn enigma_rejects_short_input() {
        assert!(enigma_decompress(&[11, 0x1C, 0x01], 0).is_err());
        assert!(enigma_decompress(&[99, 0, 0, 0, 0, 0], 0).is_err());
    }
}
