//! MT6835 frames (datasheet rev 1.3, sections 7.6.8 and 7.8).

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

/// Decode registers 0x003 to 0x006.
pub fn parse(reply: [u16; 2]) -> Result<u32, EncoderError> {
    let ([a, b], [c, d]) = (reply[0].to_be_bytes(), reply[1].to_be_bytes());
    let reply = [a, b, c, d];
    // A line stuck low has a valid CRC, so test for it first. This also drops a
    // true zero angle, one reading in two million, which the drive tolerates.
    if reply == [0; 4] || reply == [0xFF; 4] {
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

    fn frame(angle: u32, status: u32) -> [u16; 2] {
        let [_, a, b, c] = (angle << 3 | status).to_be_bytes();
        [u16::from_be_bytes([a, b]), u16::from_be_bytes([c, crc(&[a, b, c])])]
    }

    #[test]
    fn crc_matches_the_published_check_value() {
        // CRC-8/SMBUS of "123456789".
        assert_eq!(crc(b"123456789"), 0xF4);
    }

    #[test]
    fn angles_round_trip() {
        for angle in [1, 0x0F_FFFF, 0x10_0000, 0x15_5555, 0x1F_FFFE] {
            assert_eq!(parse(frame(angle, 0)), Ok(angle));
        }
    }

    #[test]
    fn status_and_dead_lines_are_errors() {
        assert_eq!(parse(frame(1234, 0b001)), Err(EncoderError::Sensor));
        assert_eq!(parse(frame(1234, 0b010)), Err(EncoderError::WeakMagnet));
        assert_eq!(parse(frame(1234, 0b100)), Err(EncoderError::Sensor));
        assert_eq!(parse([0; 2]), Err(EncoderError::NoReply));
        assert_eq!(parse([0xFFFF; 2]), Err(EncoderError::NoReply));
    }

    #[test]
    fn every_single_bit_error_is_caught() {
        let good = frame(0x12_3456, 0);
        for bit in 0..32 {
            let mut bad = good;
            bad[bit / 16] ^= 1 << (bit % 16);
            assert_eq!(parse(bad), Err(EncoderError::Crc), "bit {bit}");
        }
    }
}
