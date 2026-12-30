//! Where she is touched, in terms that any backend can answer.
//!
//! The presenter declares an ordered list of regions and says which of them
//! contains a point of the last returned picture. How it knows is its own
//! matter. An answer is never logged, saved or shown: printing one says only
//! that there is one.
use std::fmt;

/// Regions a presenter may declare.
pub const MAX_REGIONS: u8 = 32;

/// A region by its position in the presenter's list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RegionHandle(pub u8);

/// What the presenter says about one point.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum TouchRegion {
    /// The first declared region that contains it.
    Region(RegionHandle),
    /// It is in no declared region.
    Elsewhere,
    /// It cannot be told, or there is no point: from her menu, for example.
    #[default]
    Unavailable,
}

impl fmt::Debug for RegionHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}
impl fmt::Debug for TouchRegion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// The places a rule answers to. It never answers to [`TouchRegion::Unavailable`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RegionSet {
    /// One bit for each region, the first one lowest.
    pub named: u32,
    pub elsewhere: bool,
}

impl RegionSet {
    pub(crate) fn contains(self, region: TouchRegion) -> bool {
        match region {
            TouchRegion::Region(RegionHandle(index)) => {
                index < MAX_REGIONS && self.named & (1 << index) != 0
            }
            TouchRegion::Elsewhere => self.elsewhere,
            TouchRegion::Unavailable => false,
        }
    }

    /// Whether it names something, and only regions among the first `regions`.
    pub(crate) fn valid(self, regions: u8) -> bool {
        (self.named != 0 || self.elsewhere)
            && (1..=MAX_REGIONS).contains(&regions)
            && u64::from(self.named) < 1 << regions
    }
}
