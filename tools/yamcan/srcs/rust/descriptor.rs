//! Network descriptor types independent of generated bus and signal identifiers.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    Numeric,
    Boolean,
    Enum,
}

impl SignalKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Numeric => "Numeric",
            Self::Boolean => "Boolean",
            Self::Enum => "Enum",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusInterfaceType {
    Physical,
    Virtual,
}

impl BusInterfaceType {
    pub const fn variant_name(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Virtual => "Virtual",
        }
    }
}

#[derive(Clone, Copy)]
pub struct BusDescriptor<B> {
    pub name: B,
    pub interface_type: BusInterfaceType,
}

impl<B> BusDescriptor<B> {
    pub fn is_virtual(&self) -> bool {
        self.interface_type == BusInterfaceType::Virtual
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Little,
    Big,
}

impl ByteOrder {
    pub const fn variant_name(self) -> &'static str {
        match self {
            Self::Little => "Little",
            Self::Big => "Big",
        }
    }
}

pub const fn raw_mask(width: u8) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}
