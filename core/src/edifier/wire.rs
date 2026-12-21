//! Original sans-I/O framing implementation for the Edifier BES-style control link.
//! Request frames are confirmed by NeoBuds Plus captures. Response framing and
//! XOR are corroborated by published Edifier-family interoperability research;
//! verify actual NeoBuds responses before enabling any live driver.

const APP: u8 = 0xec;
const XOR: u8 = 0xa5;
const PREFIX: usize = 5;
const OVERHEAD: usize = PREFIX + 1;
/// Conservative implementation bound, rather than a claimed device limit.
pub const MAX_PAYLOAD: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Request,
    Response,
}

impl Direction {
    fn header(self) -> u8 {
        match self { Self::Request => 0xaa, Self::Response => 0xbb }
    }
    fn parse(byte: u8) -> Option<Self> {
        match byte { 0xaa => Some(Self::Request), 0xbb => Some(Self::Response), _ => None }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Frame {
    pub direction: Direction,
    pub command: u8,
    /// Unmasked payload; keep identification/state interpretation outside the wire codec.
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error { Header, Length, Checksum }

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |sum, b| sum.wrapping_add(*b))
}

/// Encode a protocol frame with XOR-masked payload. This builds bytes only; no I/O.
pub fn encode(frame: &Frame) -> Result<Vec<u8>, Error> {
    if frame.payload.len() > MAX_PAYLOAD { return Err(Error::Length); }
    let length = (frame.payload.len() as u16).to_be_bytes();
    let mut bytes = vec![frame.direction.header(), APP, frame.command, length[0], length[1]];
    bytes.extend(frame.payload.iter().map(|byte| *byte ^ XOR));
    bytes.push(checksum(&bytes));
    Ok(bytes)
}

/// Decode exactly one complete frame; reject stray bytes, unknown headers or bad checksum.
pub fn decode(bytes: &[u8]) -> Result<Frame, Error> {
    if bytes.len() < OVERHEAD { return Err(Error::Length); }
    let direction = Direction::parse(bytes[0]).ok_or(Error::Header)?;
    if bytes[1] != APP { return Err(Error::Header); }
    let len = u16::from_be_bytes([bytes[3], bytes[4]]) as usize;
    if len > MAX_PAYLOAD || bytes.len() != OVERHEAD + len { return Err(Error::Length); }
    if checksum(&bytes[..bytes.len() - 1]) != bytes[bytes.len() - 1] {
        return Err(Error::Checksum);
    }
    Ok(Frame { direction, command: bytes[2], payload: bytes[PREFIX..PREFIX + len].iter().map(|b| *b ^ XOR).collect() })
}

/// Reassemble split or combined RFCOMM frames. Resynchronizes on the expected header.
/// Neither legacy response headers nor other dialects are claimed for NeoBuds Plus.
#[derive(Default)]
pub struct StreamDecoder { buffer: Vec<u8> }

impl StreamDecoder {
    pub fn reset(&mut self) { self.buffer.clear(); }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Frame> {
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let start = self.buffer.windows(2).position(|pair| Direction::parse(pair[0]).is_some() && pair[1] == APP);
            match start {
                Some(n) => { if n > 0 { self.buffer.drain(..n); } }
                None => {
                    let trailing_header = self.buffer.last().copied().filter(|b| Direction::parse(*b).is_some());
                    self.buffer.clear();
                    if let Some(b) = trailing_header { self.buffer.push(b); }
                    break;
                }
            }
            if self.buffer.len() < PREFIX { break; }
            let length = u16::from_be_bytes([self.buffer[3], self.buffer[4]]) as usize;
            if length > MAX_PAYLOAD { self.buffer.drain(..1); continue; }
            let total = OVERHEAD + length;
            if self.buffer.len() < total { break; }
            match decode(&self.buffer[..total]) {
                Ok(frame) => { self.buffer.drain(..total); out.push(frame); }
                Err(_) => { self.buffer.drain(..1); }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_neobuds_queries() {
        let cases = [(0xd8, 0x6e), (0xc9, 0x5f), (0xc6, 0x5c), (0xc3, 0x59),
            (0xf2, 0x88), (0x68, 0xfe), (0xcc, 0x62), (0xd5, 0x6b), (0x08, 0x9e), (0x5f, 0xf5)];
        for (command, crc) in cases {
            let frame = Frame { direction: Direction::Request, command, payload: vec![] };
            let wire = [0xaa, 0xec, command, 0, 0, crc];
            assert_eq!(encode(&frame).unwrap(), wire);
            assert_eq!(decode(&wire).unwrap(), frame);
        }
    }

    #[test]
    fn captured_neobuds_noise_slot_and_six_values() {
        // Numeric mode values only: the UI labels are awaiting owner confirmation.
        let cases = [(1, 0xa4, 0xb7), (2, 0xa7, 0xba), (3, 0xa6, 0xb9),
                     (4, 0xa1, 0xb4), (5, 0xa0, 0xb3), (6, 0xa3, 0xb6)];
        for (value, encrypted, crc) in cases {
            let frame = Frame { direction: Direction::Request, command: 0xc1, payload: vec![0x1f, value] };
            let wire = [0xaa, 0xec, 0xc1, 0, 2, 0xba, encrypted, crc];
            assert_eq!(encode(&frame).unwrap(), wire);
            assert_eq!(decode(&wire).unwrap(), frame);
        }
    }

    #[test]
    fn rejects_wrong_length_and_checksum() {
        assert_eq!(decode(&[0xaa, 0xec, 0xc1, 0, 2, 0xba, 0xa4, 0]), Err(Error::Checksum));
        assert_eq!(decode(&[0xaa, 0xec, 0xc1, 0, 2, 0xba]), Err(Error::Length));
        assert_eq!(decode(&[0xaa, 0x00, 0xc1, 0, 2, 0xba, 0xa4, 0xb7]), Err(Error::Header));
    }

    #[test]
    fn stream_handles_fragmentation_and_multiple_frames() {
        let first = [0xaa, 0xec, 0xc1, 0, 2, 0xba, 0xa4, 0xb7];
        let second = [0xaa, 0xec, 0xcc, 0, 0, 0x62];
        let mut decoder = StreamDecoder::default();
        assert!(decoder.push(&[0x00, 0xaa]).is_empty());
        assert!(decoder.push(&first[1..4]).is_empty());
        let both = [&first[4..], &second[..]].concat();
        let frames = decoder.push(&both);
        assert_eq!(frames, vec![decode(&first).unwrap(), decode(&second).unwrap()]);
    }

    #[test]
    fn synthetic_response_roundtrip_and_recovery() {
        // Synthetic response fixture, NOT a NeoBuds battery claim.
        let frame = Frame { direction: Direction::Response, command: 0xf2, payload: vec![3, 50, 51, 0] };
        let wire = encode(&frame).unwrap();
        let mut damaged = wire.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        damaged.extend_from_slice(&wire);
        let mut decoder = StreamDecoder::default();
        assert_eq!(decoder.push(&damaged), vec![frame]);
    }
}
