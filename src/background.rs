#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesktopBackground {
    #[default]
    Stars,
    Landscape,
    Matrix,
    Circuit,
    NoBackground,
}

impl DesktopBackground {
    pub const ALL: [Self; 5] = [
        Self::Stars,
        Self::Landscape,
        Self::Matrix,
        Self::Circuit,
        Self::NoBackground,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Stars => "Stars",
            Self::Landscape => "Landscape",
            Self::Matrix => "Matrix",
            Self::Circuit => "Circuit",
            Self::NoBackground => "No background",
        }
    }

    pub const fn menu_key(self) -> char {
        match self {
            Self::Stars => 's',
            Self::Landscape => 'l',
            Self::Matrix => 'm',
            Self::Circuit => 'c',
            Self::NoBackground => 'n',
        }
    }
}
