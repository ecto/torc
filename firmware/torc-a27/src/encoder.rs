//! MT6835 frames (datasheet rev 1.3, sections 7.6.8 and 7.8).
//!
//! The MT6826S (rev 1.1, section 8.6.8) answers the same request with the same
//! 24 bits, status and CRC. Its 15-bit angle fills the upper bits and the other
//! six are zero, so both read the same here.

use torc_control::EncoderError;

/// Burst read of the angle from register 0x003, then two words of reply.
pub const REQUEST: [u16; 3] = [0xA003, 0, 0];

/// CRC-8, x^8 + x^2 + x + 1, over angle and status. The datasheet does not
/// give the initial value; zero is assumed and needs checking on a bench.
fn crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ byte, |c, _| if c & 0x80 != 0 { c << 1 ^ 0x07 } else { c << 1 })
    })
}

/// Decode the reply to [`REQUEST`]: one word while the encoder still listens, then
/// registers 0x003 to 0x006.
pub fn parse(reply: [u16; 3]) -> Result<u32, EncoderError> {
    let ([a, b], [c, d]) = (reply[1].to_be_bytes(), reply[2].to_be_bytes());
    // A line stuck low and an angle of zero both read as zeros with a valid CRC.
    // But while the encoder listens nobody drives the line, and its pull-up
    // lifts it. Only the later bits count, because it rises slowly.
    let stuck_low = reply[0] & 0xFF == 0;
    let reply = [a, b, c, d];
    if (reply == [0; 4] && stuck_low) || reply == [0xFF; 4] {
        return Err(EncoderError::NoReply);
    }
    if crc(&reply[..3]) != reply[3] {
        return Err(EncoderError::Crc);
    }
    let word = u32::from_be_bytes([0, reply[0], reply[1], reply[2]]);
    if word & 0b010 != 0 {
        return Err(EncoderError::WeakMagnet);
    }
    if word & 0b101 != 0 {
        return Err(EncoderError::Sensor);
    }
    Ok(word >> 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line slowly rising while the encoder listens.
    const IDLE: u16 = 0x3FFF;

    fn frame(angle: u32, status: u32) -> [u16; 3] {
        let [_, a, b, c] = (angle << 3 | status).to_be_bytes();
        [IDLE, u16::from_be_bytes([a, b]), u16::from_be_bytes([c, crc(&[a, b, c])])]
    }

    #[test]
    fn crc_matches_the_published_check_value() {
        // CRC-8/SMBUS of "123456789".
        assert_eq!(crc(b"123456789"), 0xF4);
    }

    #[test]
    fn angles_round_trip() {
        for angle in [0, 1, 0x0F_FFFF, 0x10_0000, 0x15_5555, 0x1F_FFFE] {
            assert_eq!(parse(frame(angle, 0)), Ok(angle));
        }
    }

    #[test]
    fn status_and_dead_lines_are_errors() {
        assert_eq!(parse(frame(1234, 0b001)), Err(EncoderError::Sensor));
        assert_eq!(parse(frame(1234, 0b010)), Err(EncoderError::WeakMagnet));
        assert_eq!(parse(frame(1234, 0b100)), Err(EncoderError::Sensor));
        assert_eq!(parse([0; 3]), Err(EncoderError::NoReply));
        assert_eq!(parse([0xFFFF; 3]), Err(EncoderError::NoReply));
    }

    /// Register contents as the MT6826S data sheet lays them out.
    #[test]
    fn mt6826s_angles_read_the_same() {
        for angle in [0u32, 1, 0x2AAA, 0x4000, 0x7FFF] {
            for status in 0..8u8 {
                let registers = [(angle >> 7) as u8, (angle as u8 & 0x7F) << 1, status];
                let [a, b, c] = registers;
                let reply = [IDLE, u16::from_be_bytes([a, b]), u16::from_be_bytes([c, crc(&registers)])];
                let want = match status {
                    0 => Ok(angle << 6),
                    s if s & 2 != 0 => Err(EncoderError::WeakMagnet),
                    _ => Err(EncoderError::Sensor),
                };
                assert_eq!(parse(reply), want, "{angle:x} {status}");
            }
        }
    }

    #[test]
    fn every_single_bit_error_is_caught() {
        let good = frame(0x12_3456, 0);
        for bit in 0..32 {
            let mut bad = good;
            bad[1 + bit / 16] ^= 1 << (bit % 16);
            assert_eq!(parse(bad), Err(EncoderError::Crc), "bit {bit}");
        }
    }
}
