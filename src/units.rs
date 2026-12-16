//! Identifiers in sections 3 and 4 of the tag 44252 specification.

use core::fmt;

/// The 50 standard units registered by the Metrological CBOR (tag 44252) specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u16)]
pub enum Unit {
    One = 1,
    WattHour = 2,
    Watt = 3,
    Ampere = 4,
    Volt = 5,
    Percent = 6,
    Celsius = 7,
    Second = 8,
    Hertz = 9,
    VoltAmpereReactive = 10,
    VoltAmpere = 11,
    AmpereHour = 12,
    VoltAmpereReactiveHour = 13,
    Ohm = 14,
    Meter = 15,
    Gram = 16,
    Kelvin = 17,
    Hour = 18,
    Minute = 19,
    Joule = 20,
    Pascal = 21,
    BitPerSecond = 22,
    Siemens = 23,
    Mole = 24,
    Candela = 25,
    Newton = 26,
    Coulomb = 27,
    Farad = 28,
    Weber = 29,
    Tesla = 30,
    Henry = 31,
    Lumen = 32,
    Lux = 33,
    Becquerel = 34,
    Gray = 35,
    Sievert = 36,
    Katal = 37,
    Radian = 38,
    Steradian = 39,
    Day = 60,
    Degree = 61,
    Litre = 62,
    Tonne = 63,
    Permille = 64,
    PartsPerMillion = 65,
    Bit = 120,
    Byte = 121,
    BytePerSecond = 122,
    SquareMeter = 140,
    CubicMeter = 141,
}

impl Unit {
    pub const ALL: &'static [Unit] = &[
        Unit::One,
        Unit::WattHour,
        Unit::Watt,
        Unit::Ampere,
        Unit::Volt,
        Unit::Percent,
        Unit::Celsius,
        Unit::Second,
        Unit::Hertz,
        Unit::VoltAmpereReactive,
        Unit::VoltAmpere,
        Unit::AmpereHour,
        Unit::VoltAmpereReactiveHour,
        Unit::Ohm,
        Unit::Meter,
        Unit::Gram,
        Unit::Kelvin,
        Unit::Hour,
        Unit::Minute,
        Unit::Joule,
        Unit::Pascal,
        Unit::BitPerSecond,
        Unit::Siemens,
        Unit::Mole,
        Unit::Candela,
        Unit::Newton,
        Unit::Coulomb,
        Unit::Farad,
        Unit::Weber,
        Unit::Tesla,
        Unit::Henry,
        Unit::Lumen,
        Unit::Lux,
        Unit::Becquerel,
        Unit::Gray,
        Unit::Sievert,
        Unit::Katal,
        Unit::Radian,
        Unit::Steradian,
        Unit::Day,
        Unit::Degree,
        Unit::Litre,
        Unit::Tonne,
        Unit::Permille,
        Unit::PartsPerMillion,
        Unit::Bit,
        Unit::Byte,
        Unit::BytePerSecond,
        Unit::SquareMeter,
        Unit::CubicMeter,
    ];

    pub const fn id(self) -> u16 {
        self as u16
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Unit::One => "1",
            Unit::WattHour => "Wh",
            Unit::Watt => "W",
            Unit::Ampere => "A",
            Unit::Volt => "V",
            Unit::Percent => "%",
            Unit::Celsius => "°C",
            Unit::Second => "s",
            Unit::Hertz => "Hz",
            Unit::VoltAmpereReactive => "var",
            Unit::VoltAmpere => "VA",
            Unit::AmpereHour => "Ah",
            Unit::VoltAmpereReactiveHour => "varh",
            Unit::Ohm => "Ω",
            Unit::Meter => "m",
            Unit::Gram => "g",
            Unit::Kelvin => "K",
            Unit::Hour => "h",
            Unit::Minute => "min",
            Unit::Joule => "J",
            Unit::Pascal => "Pa",
            Unit::BitPerSecond => "bit/s",
            Unit::Siemens => "S",
            Unit::Mole => "mol",
            Unit::Candela => "cd",
            Unit::Newton => "N",
            Unit::Coulomb => "C",
            Unit::Farad => "F",
            Unit::Weber => "Wb",
            Unit::Tesla => "T",
            Unit::Henry => "H",
            Unit::Lumen => "lm",
            Unit::Lux => "lx",
            Unit::Becquerel => "Bq",
            Unit::Gray => "Gy",
            Unit::Sievert => "Sv",
            Unit::Katal => "kat",
            Unit::Radian => "rad",
            Unit::Steradian => "sr",
            Unit::Day => "d",
            Unit::Degree => "°",
            Unit::Litre => "l",
            Unit::Tonne => "t",
            Unit::Permille => "‰",
            Unit::PartsPerMillion => "ppm",
            Unit::Bit => "bit",
            Unit::Byte => "B",
            Unit::BytePerSecond => "B/s",
            Unit::SquareMeter => "m²",
            Unit::CubicMeter => "m³",
        }
    }

    pub const fn from_id(id: u16) -> Option<Self> {
        match id {
            1 => Some(Unit::One),
            2 => Some(Unit::WattHour),
            3 => Some(Unit::Watt),
            4 => Some(Unit::Ampere),
            5 => Some(Unit::Volt),
            6 => Some(Unit::Percent),
            7 => Some(Unit::Celsius),
            8 => Some(Unit::Second),
            9 => Some(Unit::Hertz),
            10 => Some(Unit::VoltAmpereReactive),
            11 => Some(Unit::VoltAmpere),
            12 => Some(Unit::AmpereHour),
            13 => Some(Unit::VoltAmpereReactiveHour),
            14 => Some(Unit::Ohm),
            15 => Some(Unit::Meter),
            16 => Some(Unit::Gram),
            17 => Some(Unit::Kelvin),
            18 => Some(Unit::Hour),
            19 => Some(Unit::Minute),
            20 => Some(Unit::Joule),
            21 => Some(Unit::Pascal),
            22 => Some(Unit::BitPerSecond),
            23 => Some(Unit::Siemens),
            24 => Some(Unit::Mole),
            25 => Some(Unit::Candela),
            26 => Some(Unit::Newton),
            27 => Some(Unit::Coulomb),
            28 => Some(Unit::Farad),
            29 => Some(Unit::Weber),
            30 => Some(Unit::Tesla),
            31 => Some(Unit::Henry),
            32 => Some(Unit::Lumen),
            33 => Some(Unit::Lux),
            34 => Some(Unit::Becquerel),
            35 => Some(Unit::Gray),
            36 => Some(Unit::Sievert),
            37 => Some(Unit::Katal),
            38 => Some(Unit::Radian),
            39 => Some(Unit::Steradian),
            60 => Some(Unit::Day),
            61 => Some(Unit::Degree),
            62 => Some(Unit::Litre),
            63 => Some(Unit::Tonne),
            64 => Some(Unit::Permille),
            65 => Some(Unit::PartsPerMillion),
            120 => Some(Unit::Bit),
            121 => Some(Unit::Byte),
            122 => Some(Unit::BytePerSecond),
            140 => Some(Unit::SquareMeter),
            141 => Some(Unit::CubicMeter),
            _ => None,
        }
    }

    /// Returns true for affine units (`°C`) whose prefixes denote differences.
    pub const fn is_affine(self) -> bool {
        matches!(self, Unit::Celsius)
    }

    /// Returns true for units that carry an implicit power (`m²`, `m³`) onto
    /// which an SI prefix MUST NOT be folded.
    pub const fn is_powered_symbol(id: u16) -> bool {
        id == 140 || id == 141
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

/// Standard symbol aliases accepted by decoders and text parsers (spec §4).
pub const STANDARD_ALIASES: &[(&str, u16)] = &[
    ("Metre", 15),
    ("Ohm", 14),
    ("Cel", 7),
    ("deg", 61),
    ("L", 62),
    ("Liter", 62),
    ("one", 1),
    ("/", 1),
    ("bps", 22),
    ("m2", 140),
    ("m3", 141),
];

/// The 25 canonical SI prefix exponents (spec §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[repr(i8)]
pub enum Prefix {
    Quecto = -30,
    Ronto = -27,
    Yocto = -24,
    Zepto = -21,
    Atto = -18,
    Femto = -15,
    Pico = -12,
    Nano = -9,
    Micro = -6,
    Milli = -3,
    Centi = -2,
    Deci = -1,
    #[default]
    None = 0,
    Deca = 1,
    Hecto = 2,
    Kilo = 3,
    Mega = 6,
    Giga = 9,
    Tera = 12,
    Peta = 15,
    Exa = 18,
    Zetta = 21,
    Yotta = 24,
    Ronna = 27,
    Quetta = 30,
}

impl Prefix {
    /// Non-empty SI prefixes ordered by descending symbol length (`"da"` first).
    pub const NON_EMPTY_LONGEST_FIRST: &'static [Prefix] = &[
        Prefix::Deca,
        Prefix::Quecto,
        Prefix::Ronto,
        Prefix::Yocto,
        Prefix::Zepto,
        Prefix::Atto,
        Prefix::Femto,
        Prefix::Pico,
        Prefix::Nano,
        Prefix::Micro,
        Prefix::Milli,
        Prefix::Centi,
        Prefix::Deci,
        Prefix::Hecto,
        Prefix::Kilo,
        Prefix::Mega,
        Prefix::Giga,
        Prefix::Tera,
        Prefix::Peta,
        Prefix::Exa,
        Prefix::Zetta,
        Prefix::Yotta,
        Prefix::Ronna,
        Prefix::Quetta,
    ];

    pub const fn exponent(self) -> i8 {
        self as i8
    }

    pub const fn symbol(self) -> &'static str {
        match self {
            Prefix::Quecto => "q",
            Prefix::Ronto => "r",
            Prefix::Yocto => "y",
            Prefix::Zepto => "z",
            Prefix::Atto => "a",
            Prefix::Femto => "f",
            Prefix::Pico => "p",
            Prefix::Nano => "n",
            Prefix::Micro => "µ",
            Prefix::Milli => "m",
            Prefix::Centi => "c",
            Prefix::Deci => "d",
            Prefix::None => "",
            Prefix::Deca => "da",
            Prefix::Hecto => "h",
            Prefix::Kilo => "k",
            Prefix::Mega => "M",
            Prefix::Giga => "G",
            Prefix::Tera => "T",
            Prefix::Peta => "P",
            Prefix::Exa => "E",
            Prefix::Zetta => "Z",
            Prefix::Yotta => "Y",
            Prefix::Ronna => "R",
            Prefix::Quetta => "Q",
        }
    }

    pub const fn from_exponent(exp: i64) -> Option<Self> {
        match exp {
            -30 => Some(Prefix::Quecto),
            -27 => Some(Prefix::Ronto),
            -24 => Some(Prefix::Yocto),
            -21 => Some(Prefix::Zepto),
            -18 => Some(Prefix::Atto),
            -15 => Some(Prefix::Femto),
            -12 => Some(Prefix::Pico),
            -9 => Some(Prefix::Nano),
            -6 => Some(Prefix::Micro),
            -3 => Some(Prefix::Milli),
            -2 => Some(Prefix::Centi),
            -1 => Some(Prefix::Deci),
            0 => Some(Prefix::None),
            1 => Some(Prefix::Deca),
            2 => Some(Prefix::Hecto),
            3 => Some(Prefix::Kilo),
            6 => Some(Prefix::Mega),
            9 => Some(Prefix::Giga),
            12 => Some(Prefix::Tera),
            15 => Some(Prefix::Peta),
            18 => Some(Prefix::Exa),
            21 => Some(Prefix::Zetta),
            24 => Some(Prefix::Yotta),
            27 => Some(Prefix::Ronna),
            30 => Some(Prefix::Quetta),
            _ => None,
        }
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

/// GUM probability distributions (spec §3.4, key 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Distribution {
    Normal = 1,
    Rectangular = 2,
    Triangular = 3,
    UShaped = 4,
    StudentT = 5,
}

impl Distribution {
    pub const fn id(self) -> u8 {
        self as u8
    }

    pub const fn name(self) -> &'static str {
        match self {
            Distribution::Normal => "normal",
            Distribution::Rectangular => "rectangular",
            Distribution::Triangular => "triangular",
            Distribution::UShaped => "u-shaped",
            Distribution::StudentT => "student-t",
        }
    }

    pub const fn from_id(id: u64) -> Option<Self> {
        match id {
            1 => Some(Distribution::Normal),
            2 => Some(Distribution::Rectangular),
            3 => Some(Distribution::Triangular),
            4 => Some(Distribution::UShaped),
            5 => Some(Distribution::StudentT),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "normal" => Some(Distribution::Normal),
            "rectangular" => Some(Distribution::Rectangular),
            "triangular" => Some(Distribution::Triangular),
            "u-shaped" => Some(Distribution::UShaped),
            "student-t" | "t" => Some(Distribution::StudentT),
            _ => None,
        }
    }
}

impl fmt::Display for Distribution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
