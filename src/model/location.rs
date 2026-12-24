//! Locations in the DecentHolograms text form `world:x:y:z[:yaw:pitch]`.

use std::fmt;
use std::str::FromStr;

use super::Vec3;

/// A position in a named world. The world is a name or a world UUID string; whether it exists is
/// not decided here (the store defers holograms of worlds that are not loaded yet).
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    /// World name or UUID text.
    pub world: String,
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
    /// Z.
    pub z: f64,
    /// Yaw in degrees (0 when the text has none).
    pub yaw: f64,
    /// Pitch in degrees (0 when the text has none).
    pub pitch: f64,
}

/// Why a location text was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocationError {
    /// The text is empty.
    Empty,
    /// The text has a number of `:` separated parts other than 4 or 6.
    WrongPartCount(usize),
    /// The world part is empty.
    EmptyWorld,
    /// A coordinate is not a finite number.
    BadNumber {
        /// Which part (`x`, `y`, `z`, `yaw`, `pitch`).
        field: &'static str,
        /// The text that was read.
        value: String,
    },
}

impl fmt::Display for LocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "the location is empty"),
            Self::WrongPartCount(n) => {
                write!(
                    f,
                    "expected world:x:y:z or world:x:y:z:yaw:pitch, got {n} parts"
                )
            }
            Self::EmptyWorld => write!(f, "the world name is empty"),
            Self::BadNumber { field, value } => write!(f, "{field} is not a number: `{value}`"),
        }
    }
}

impl std::error::Error for LocationError {}

fn number(field: &'static str, text: &str) -> Result<f64, LocationError> {
    match text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        _ => Err(LocationError::BadNumber {
            field,
            value: text.to_owned(),
        }),
    }
}

impl Location {
    /// Builds a location without rotation.
    #[must_use]
    pub fn new(world: impl Into<String>, x: f64, y: f64, z: f64) -> Self {
        Self {
            world: world.into(),
            x,
            y,
            z,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// The coordinates without the world.
    #[must_use]
    pub fn pos(&self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }

    /// Whether the world part looks like a UUID (36 characters, 4 dashes).
    #[must_use]
    pub fn world_is_uuid(&self) -> bool {
        self.world.len() == 36 && self.world.bytes().filter(|b| *b == b'-').count() == 4
    }

    /// The block centre of this location: X and Z become `floor + 0.5` (DecentHolograms `center`).
    #[must_use]
    pub fn centered(&self) -> Location {
        Location {
            x: self.x.floor() + 0.5,
            z: self.z.floor() + 0.5,
            ..self.clone()
        }
    }
}

/// Formats a coordinate with at most three decimals and at least one (`0.5`, `100.0`).
#[must_use]
pub fn format_coord(v: f64) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    let text = format!("{rounded}");
    if text.contains('.') {
        text
    } else {
        format!("{text}.0")
    }
}

impl FromStr for Location {
    type Err = LocationError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.is_empty() {
            return Err(LocationError::Empty);
        }
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 4 && parts.len() != 6 {
            return Err(LocationError::WrongPartCount(parts.len()));
        }
        let world = parts[0].trim();
        if world.is_empty() {
            return Err(LocationError::EmptyWorld);
        }
        let mut loc = Location::new(
            world,
            number("x", parts[1])?,
            number("y", parts[2])?,
            number("z", parts[3])?,
        );
        if parts.len() == 6 {
            loc.yaw = number("yaw", parts[4])?;
            loc.pitch = number("pitch", parts[5])?;
        }
        Ok(loc)
    }
}

impl fmt::Display for Location {
    /// `world:x:y:z`, plus `:yaw:pitch` when either is not zero.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}:{}",
            self.world,
            format_coord(self.x),
            format_coord(self.y),
            format_coord(self.z)
        )?;
        if self.yaw != 0.0 || self.pitch != 0.0 {
            write!(
                f,
                ":{}:{}",
                format_coord(self.yaw),
                format_coord(self.pitch)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_four_parts() {
        let l: Location = "world:0.500:100.0:-3.25".parse().unwrap();
        assert_eq!(l, Location::new("world", 0.5, 100.0, -3.25));
    }

    #[test]
    fn parses_six_parts() {
        let l: Location = "nether:1:2:3:90:-45".parse().unwrap();
        assert_eq!((l.yaw, l.pitch), (90.0, -45.0));
    }

    #[test]
    fn refuses_bad_input() {
        assert_eq!("".parse::<Location>(), Err(LocationError::Empty));
        assert_eq!(
            "w:1:2".parse::<Location>(),
            Err(LocationError::WrongPartCount(3))
        );
        assert_eq!(
            "w:1:2:3:4".parse::<Location>(),
            Err(LocationError::WrongPartCount(5))
        );
        assert_eq!(":1:2:3".parse::<Location>(), Err(LocationError::EmptyWorld));
        assert!(matches!(
            "w:a:2:3".parse::<Location>(),
            Err(LocationError::BadNumber { field: "x", .. })
        ));
        assert!("w:NaN:2:3".parse::<Location>().is_err());
        assert!("w:inf:2:3".parse::<Location>().is_err());
    }

    #[test]
    fn display_round_trips() {
        for text in ["world:0.5:100.0:0.5", "w:-1.25:64.0:7.0:90.0:10.5"] {
            let l: Location = text.parse().unwrap();
            assert_eq!(l.to_string(), text);
            assert_eq!(l.to_string().parse::<Location>().unwrap(), l);
        }
    }

    #[test]
    fn centered_snaps_to_block_middle() {
        let l = Location::new("w", -3.7, 5.0, 8.1).centered();
        assert_eq!((l.x, l.z), (-3.5, 8.5));
    }

    #[test]
    fn uuid_world_is_detected() {
        let l = Location::new("123e4567-e89b-12d3-a456-426614174000", 0.0, 0.0, 0.0);
        assert!(l.world_is_uuid());
        assert!(!Location::new("world", 0.0, 0.0, 0.0).world_is_uuid());
    }
}
