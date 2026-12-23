//! The sound lab's window, in either of two skins over the same [`lab`](crate::lab).

#[cfg(feature = "crug-skin")]
mod crug_skin;
mod shrug_skin;

/// Which widgets draw the sound lab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Skin {
    /// Multicolour, built with shrug (`egui_audio`).
    #[default]
    Shrug,
    /// One accent colour, built with crug.
    #[cfg(feature = "crug-skin")]
    Crug,
}

impl std::str::FromStr for Skin {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "shrug" => Ok(Skin::Shrug),
            #[cfg(feature = "crug-skin")]
            "crug" => Ok(Skin::Crug),
            _ => Err(format!("unknown skin {s:?} (shrug or crug)")),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub skin: Skin,
    pub kit: Option<String>,
    pub voice: Option<String>,
    pub device: Option<usize>,
    pub no_audio: bool,
    pub play: bool,
    /// Window size in points; each skin has its own default.
    pub size: Option<[f32; 2]>,
    /// Save a PPM screenshot after a few frames and quit.
    pub screenshot: Option<String>,
}

/// Open the sound lab and run it until its window closes.
pub fn run(o: Options) -> Result<(), Box<dyn std::error::Error>> {
    match o.skin {
        Skin::Shrug => shrug_skin::run(o),
        #[cfg(feature = "crug-skin")]
        Skin::Crug => crug_skin::run(o),
    }
}
