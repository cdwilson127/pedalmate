//! What the app tells the sound, once a frame: how the rider is riding and
//! what lies around them. Plain numbers only, so the app maps its own ride,
//! map and renderer onto it.
//!
//! Positions are world metres in a right-handed frame with y up (the
//! renderer's own); velocities are metres per second in the same frame.

/// One frame of the ride, as the sound needs it.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The ride is paused: the sound fades out, and back in when it resumes.
    pub paused: bool,
    /// Road speed, metres per second.
    pub speed: f32,
    /// Pedal revolutions per minute.
    pub cadence: f32,
    /// Watts.
    pub power: f32,
    /// The rider's FTP in watts: how hard `power` is for them (breathing).
    pub ftp: f32,
    /// Rise over run: 0.05 is 5 % up, negative is down.
    pub gradient: f32,
    /// What the tyres roll on now.
    pub surface: Surface,
    /// How wet the road is, 0 dry to 1 standing water.
    pub wet: f32,
    /// Braking, 0 none to 1 hard.
    pub brake: f32,
    /// The gear in use when virtual shifting is on; `None` otherwise.
    pub gear: Option<Gear>,
    /// Counts shifts: one more for each shift. The sound plays a shift for
    /// each step it sees (up or down from the change in `gear`), so a
    /// dropped frame never loses one.
    pub shifts: u32,
    /// Wheel circumference in metres (2.1 for a 700x25 road tyre).
    pub wheel: f32,
    /// Where the rider's head is and which way it faces.
    pub ears: Pose,

    /// How much of each kind of place lies around the rider. Any scale:
    /// the sound compares them with each other and glides between them.
    /// All zero means open farmland.
    pub places: Places,
    /// 0 at night to 1 in daylight: birds by day, crickets and frogs by night.
    pub daylight: f32,
    /// Rain, 0 none to 1 a downpour.
    pub rain: f32,
    /// Wind speed of the weather, metres per second. The gusts are the
    /// sound's own.
    pub wind: f32,
    /// How close and thick the trees beside the road are, 0 to 1: leaves
    /// rustle and the wind in them roars.
    pub trees: f32,
    /// Metres to the nearest wall on the left and on the right (a house, a
    /// shop front), `f32::INFINITY` for none within 25 m. Your own bike
    /// sounds back off them as you pass.
    pub walls: [f32; 2],
    /// Things that make a sound where they are: streams, farmyards, cafés.
    /// For something long, such as a stream or the shore, give the nearest
    /// point of it each frame: it slides along with you.
    pub sources: Vec<Source>,
    /// Other riders near you (the nearest dozen is plenty).
    pub riders: Vec<OtherRider>,
    /// Cars on the road near you.
    pub cars: Vec<Car>,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame {
            paused: false,
            speed: 0.0,
            cadence: 0.0,
            power: 0.0,
            ftp: 250.0,
            gradient: 0.0,
            surface: Surface::Asphalt,
            wet: 0.0,
            brake: 0.0,
            gear: None,
            shifts: 0,
            wheel: 2.1,
            ears: Pose::default(),
            places: Places::default(),
            daylight: 1.0,
            rain: 0.0,
            wind: 2.0,
            trees: 0.0,
            walls: [f32::INFINITY; 2],
            sources: Vec::new(),
            riders: Vec::new(),
            cars: Vec::new(),
        }
    }
}

/// What the road is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Surface {
    /// Smooth tarmac.
    #[default]
    Asphalt,
    /// Chip seal: stones rolled into tar, coarse and loud.
    Chipseal,
    /// Setts and cobbles.
    Cobbles,
    /// Loose gravel.
    Gravel,
    /// Packed earth.
    Dirt,
}

impl Surface {
    pub const ALL: [Surface; 5] = [
        Surface::Asphalt,
        Surface::Chipseal,
        Surface::Cobbles,
        Surface::Gravel,
        Surface::Dirt,
    ];
}

/// A gear: teeth on the chainring and on the sprocket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gear {
    pub ring: u8,
    pub cog: u8,
}

/// A position and the way it faces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub pos: [f32; 3],
    /// Need not be level or of length one.
    pub forward: [f32; 3],
}

impl Default for Pose {
    fn default() -> Pose {
        Pose {
            pos: [0.0, 1.6, 0.0],
            forward: [0.0, 0.0, -1.0],
        }
    }
}

/// How much of each kind of place there is around the rider.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Places {
    /// Fields and pasture: birds, sheep and cows, a tractor far off.
    pub farmland: f32,
    /// Houses and streets: dogs, a lawnmower, traffic, a church bell.
    pub town: f32,
    /// Rainforest: insects, tropical birds, dripping leaves.
    pub jungle: f32,
    /// Mountain pasture: cowbells, wind in the pines, a stream far off.
    pub alpine: f32,
    /// The sea: waves and gulls.
    pub coast: f32,
}

impl Places {
    pub fn as_array(&self) -> [f32; 5] {
        [
            self.farmland,
            self.town,
            self.jungle,
            self.alpine,
            self.coast,
        ]
    }
}

/// Something in the world that makes a sound where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Stays the same while the thing is in reach.
    pub id: u32,
    pub kind: SourceKind,
    pub pos: [f32; 3],
}

/// The kinds of things placed in the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// A brook babbling over stones.
    Stream,
    /// A river: deeper, rushing.
    River,
    /// Falling water.
    Waterfall,
    /// A fountain in a square.
    Fountain,
    /// Animals about a farm: hens, a rooster, cows, sheep, a dog.
    Farmyard,
    /// People at tables, cups and cutlery, a coffee machine.
    Cafe,
    /// A church: its bell tolls now and then.
    Church,
    /// Someone mowing a lawn.
    Lawnmower,
    /// A dog in a garden that barks at you.
    Dog,
    /// Waves breaking on the shore.
    Shore,
}

/// Another rider near you.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OtherRider {
    pub id: u32,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub cadence: f32,
    /// Not pedalling: their freehub ticks.
    pub coasting: bool,
}

/// A car near you.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Car {
    pub id: u32,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
}
