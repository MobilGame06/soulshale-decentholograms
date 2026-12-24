//! The facing (yaw) of a hologram or line.

use std::fmt;

/// A yaw in degrees, normalised into `-180..=180`. Only head, small head and entity lines use it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Facing(pub f64);

/// Why a facing was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacingError;

impl fmt::Display for FacingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Facing must be a valid number between -180 and 180.")
    }
}

impl std::error::Error for FacingError {}

impl Facing {
    /// South (yaw 0).
    pub const SOUTH: Facing = Facing(0.0);
    /// West (yaw 90).
    pub const WEST: Facing = Facing(90.0);
    /// North (yaw 180).
    pub const NORTH: Facing = Facing(180.0);
    /// East (yaw -90, the same as 270).
    pub const EAST: Facing = Facing(-90.0);

    /// Parses `-180..180` or `NORTH|EAST|SOUTH|WEST` (any case).
    ///
    /// # Errors
    /// [`FacingError`] for anything else, including numbers out of range.
    pub fn parse(text: &str) -> Result<Facing, FacingError> {
        let t = text.trim();
        match t.to_ascii_uppercase().as_str() {
            "NORTH" => return Ok(Facing::NORTH),
            "EAST" => return Ok(Facing::EAST),
            "SOUTH" => return Ok(Facing::SOUTH),
            "WEST" => return Ok(Facing::WEST),
            _ => {}
        }
        match t.parse::<f64>() {
            Ok(v) if v.is_finite() && (-180.0..=180.0).contains(&v) => Ok(Facing(v)),
            _ => Err(FacingError),
        }
    }

    /// Normalises any angle into `-180..=180`.
    #[must_use]
    pub fn normalized(deg: f64) -> Facing {
        let mut v = deg % 360.0;
        if v > 180.0 {
            v -= 360.0;
        } else if v < -180.0 {
            v += 360.0;
        }
        Facing(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cardinals_and_numbers() {
        assert_eq!(Facing::parse("north"), Ok(Facing(180.0)));
        assert_eq!(Facing::parse("East"), Ok(Facing(-90.0)));
        assert_eq!(Facing::parse("-12.5"), Ok(Facing(-12.5)));
        assert_eq!(Facing::parse("180"), Ok(Facing(180.0)));
    }

    #[test]
    fn refuses_out_of_range_and_garbage() {
        assert!(Facing::parse("181").is_err());
        assert!(Facing::parse("-181").is_err());
        assert!(Facing::parse("up").is_err());
        assert!(Facing::parse("NaN").is_err());
    }

    #[test]
    fn normalizes() {
        assert_eq!(Facing::normalized(270.0), Facing(-90.0));
        assert_eq!(Facing::normalized(-270.0), Facing(90.0));
        assert_eq!(Facing::normalized(720.0), Facing(0.0));
    }
}
