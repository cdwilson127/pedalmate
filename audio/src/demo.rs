//! A simulated two-minute ride for listening to the sound without the app:
//! out of a farm gate, through farmland and over a stream, down into a
//! town (houses, a lawnmower, a dog, cars, a church, a café, cobbles,
//! another rider) and on into jungle as the rain comes, up a gravel climb
//! and over the top. It is also how the app is meant to fill a `Frame`.

use crate::frame::{Car, Frame, Gear, OtherRider, Places, Pose, Source, SourceKind, Surface};

/// The demo's road: gently winding, in world metres, y up.
pub struct Road;

impl Road {
    /// Heading (radians from -z towards +x) at a distance along the road.
    fn heading(s: f32) -> f32 {
        0.35 * (s / 260.0).sin() + 0.2 * (s / 97.0).sin()
    }

    /// The road's point and its forward and right directions at `s`.
    pub fn at(s: f32) -> ([f32; 3], [f32; 3], [f32; 3]) {
        // Integrate the heading in 5 m steps (cheap and plenty smooth).
        let (mut x, mut z) = (0.0f32, 0.0f32);
        let mut t = 0.0;
        while t + 5.0 < s {
            let h = Road::heading(t + 2.5);
            x += h.sin() * 5.0;
            z -= h.cos() * 5.0;
            t += 5.0;
        }
        let h = Road::heading((t + s) * 0.5);
        x += h.sin() * (s - t);
        z -= h.cos() * (s - t);
        let h = Road::heading(s);
        let fwd = [h.sin(), 0.0, -h.cos()];
        let right = [-fwd[2], 0.0, fwd[0]];
        ([x, 0.0, z], fwd, right)
    }

    /// A point `lateral` metres right of the road at `s`, `up` metres up.
    pub fn beside(s: f32, lateral: f32, up: f32) -> [f32; 3] {
        let (p, _, r) = Road::at(s);
        [p[0] + r[0] * lateral, p[1] + up, p[2] + r[2] * lateral]
    }
}

/// Smooth step from 0 at `a` to 1 at `b`.
fn ramp(t: f32, a: f32, b: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Linear blend of `x` to `y` as `w` goes 0 to 1.
fn mix(x: f32, y: f32, w: f32) -> f32 {
    x + (y - x) * w
}

/// The ride, advanced one video frame at a time.
pub struct Ride {
    pub t: f32,
    /// Metres ridden.
    pub s: f32,
    pub speed: f32,
    shifts: u32,
    cog: u8,
    /// Where things were placed, by distance along the road (worked out
    /// from when the rider reaches them).
    marks: Marks,
    car_s: [f32; 2],
    rider_s: f32,
}

struct Marks {
    farmyard: f32,
    stream: f32,
    lawnmower: f32,
    dog: f32,
    church: f32,
    fountain: f32,
    cafe: f32,
    river: f32,
}

/// Seconds the ride lasts.
pub const LENGTH: f32 = 120.0;

impl Ride {
    pub fn new() -> Ride {
        // Rehearse the ride once to learn where the rider is when.
        let mut probe = Ride::blank();
        let mut at = Vec::with_capacity(7300);
        while probe.t < LENGTH {
            probe.advance(1.0 / 60.0);
            at.push((probe.t, probe.s));
        }
        let s_at = |t: f32| at.iter().find(|x| x.0 >= t).map_or(0.0, |x| x.1);
        let mut r = Ride::blank();
        r.marks = Marks {
            farmyard: s_at(17.0),
            stream: s_at(27.0),
            lawnmower: s_at(51.0),
            dog: s_at(57.0),
            church: s_at(66.0) + 70.0,
            fountain: s_at(67.5),
            cafe: s_at(71.0),
            river: s_at(97.0),
        };
        r
    }

    fn blank() -> Ride {
        Ride {
            t: 0.0,
            s: 0.0,
            speed: 0.0,
            shifts: 0,
            cog: 17,
            marks: Marks {
                farmyard: 0.0,
                stream: 0.0,
                lawnmower: 0.0,
                dog: 0.0,
                church: 0.0,
                fountain: 0.0,
                cafe: 0.0,
                river: 0.0,
            },
            car_s: [0.0; 2],
            rider_s: 0.0,
        }
    }

    /// Target speed, cadence, power and gradient at a moment.
    fn plan(t: f32) -> (f32, f32, f32, f32) {
        match t {
            t if t < 6.0 => (
                8.3 * ramp(t, 0.0, 6.0),
                85.0 * ramp(t, 0.0, 1.5),
                mix(380.0, 230.0, t / 6.0),
                0.0,
            ),
            t if t < 30.0 => (9.0, 88.0, 210.0, 0.005),
            // Over the top and down: coasting.
            t if t < 38.0 => (mix(9.0, 13.5, ramp(t, 30.0, 37.0)), 0.0, 0.0, -0.045),
            // Braking into town, then pedalling again.
            t if t < 41.0 => (
                mix(13.5, 8.5, ramp(t, 38.0, 40.5)),
                if t > 40.0 { 80.0 } else { 0.0 },
                if t > 40.0 { 150.0 } else { 0.0 },
                -0.01,
            ),
            t if t < 84.0 => (8.0, 84.0, 170.0, 0.0),
            t if t < 100.0 => (7.5, 86.0, 190.0, 0.01),
            // The climb: heavy going.
            t if t < 114.0 => (
                mix(7.5, 4.4, ramp(t, 100.0, 103.0)),
                72.0,
                mix(190.0, 335.0, ramp(t, 99.0, 103.0)),
                0.075,
            ),
            // Over the crest, coasting down.
            _ => (mix(4.4, 11.0, ramp(t, 114.0, 120.0)), 0.0, 0.0, -0.05),
        }
    }

    fn advance(&mut self, dt: f32) {
        self.t += dt;
        let (v, ..) = Ride::plan(self.t);
        self.speed = v;
        self.s += v * dt;
        // A car comes the other way at 52 s and one overtakes at 61 s;
        // another rider passes from 72 s.
        if self.t >= 52.0 - 6.0 && self.car_s[0] == 0.0 {
            self.car_s[0] = self.s + 6.0 * (13.9 + 8.0);
        }
        if self.car_s[0] != 0.0 {
            self.car_s[0] -= 13.9 * dt;
        }
        if self.t >= 61.0 - 5.0 && self.car_s[1] == 0.0 {
            self.car_s[1] = self.s - 5.0 * (15.5 - 8.0);
        }
        if self.car_s[1] != 0.0 {
            self.car_s[1] += 15.5 * dt;
        }
        if self.t >= 72.0 && self.rider_s == 0.0 {
            self.rider_s = self.s - 18.0;
        }
        if self.rider_s != 0.0 {
            self.rider_s += if self.t < 79.0 { 10.5 } else { 9.0 } * dt;
        }
    }

    /// Moves the ride on by `dt` seconds and gives the frame for then.
    pub fn frame(&mut self, dt: f32) -> Frame {
        self.advance(dt);
        let t = self.t;
        let (_, cadence, power, gradient) = Ride::plan(t);
        let (pos, fwd, _) = Road::at(self.s);

        // Gears: up through the start, down for town, down for the climb.
        let want: u8 = match t {
            t if t < 3.0 => 17,
            t if t < 5.0 => 15,
            t if t < 40.5 => 14,
            t if t < 41.3 => 16,
            t if t < 99.5 => 17,
            t if t < 100.5 => 19,
            t if t < 101.5 => 21,
            t if t < 115.0 => 24,
            _ => 15,
        };
        if want != self.cog {
            self.cog = want;
            self.shifts += 1;
        }

        let town = ramp(t, 40.0, 48.0) * (1.0 - ramp(t, 80.0, 90.0));
        let jungle = ramp(t, 80.0, 90.0);
        let farmland = 1.0 - town - jungle;
        let surface = match t {
            t if (14.0..20.5).contains(&t) => Surface::Chipseal,
            t if (64.0..72.0).contains(&t) => Surface::Cobbles,
            t if (96.0..107.0).contains(&t) => Surface::Gravel,
            _ => Surface::Asphalt,
        };
        let rain = ramp(t, 84.0, 94.0) * 0.7;
        let wet = ramp(t, 86.0, 100.0) * 0.8;

        // Houses close to the road in town, with gaps between.
        let mut walls = [f32::INFINITY; 2];
        if town > 0.6 {
            let k = (self.s / 18.0).floor() as i32;
            if k % 3 != 0 {
                walls[0] = 5.0 + (k % 4) as f32;
            }
            if (k + 1) % 4 != 0 {
                walls[1] = 6.5 + (k % 3) as f32;
            }
            // Open square around the fountain and café.
            if (66.0..71.5).contains(&t) {
                walls = [f32::INFINITY, 9.0];
            }
        }

        let m = &self.marks;
        let mut sources = Vec::with_capacity(8);
        let mut add =
            |id: u32, kind: SourceKind, pos: [f32; 3]| sources.push(Source { id, kind, pos });
        add(1, SourceKind::Farmyard, Road::beside(m.farmyard, 35.0, 0.0));
        add(2, SourceKind::Stream, Road::beside(m.stream, 0.0, -2.0));
        if town > 0.1 {
            add(
                3,
                SourceKind::Lawnmower,
                Road::beside(m.lawnmower, -24.0, -1.2),
            );
            add(4, SourceKind::Dog, Road::beside(m.dog, 12.0, -1.0));
            add(
                6,
                SourceKind::Fountain,
                Road::beside(m.fountain, -11.0, -1.0),
            );
            add(7, SourceKind::Cafe, Road::beside(m.cafe, 8.0, -0.5));
        }
        if t > 58.0 && t < 90.0 {
            add(5, SourceKind::Church, Road::beside(m.church, -60.0, 20.0));
        }
        if t > 85.0 {
            // A river runs beside the road for a while: its nearest point
            // slides along with the rider.
            let along = (self.s - m.river).clamp(-150.0, 300.0);
            add(
                8,
                SourceKind::River,
                Road::beside(m.river + along, 38.0, -4.0),
            );
        }

        let mut cars = Vec::new();
        for (i, &cs) in self.car_s.iter().enumerate() {
            if cs != 0.0 && (cs - self.s).abs() < 350.0 {
                let (_, cf, _) = Road::at(cs.max(0.0));
                let (lat, v) = if i == 0 { (3.6, -13.9) } else { (1.9, 15.5) };
                cars.push(Car {
                    id: 100 + i as u32,
                    pos: Road::beside(cs.max(0.0), lat, 0.6),
                    vel: [cf[0] * v, 0.0, cf[2] * v],
                });
            }
        }
        let mut riders = Vec::new();
        if self.rider_s != 0.0 && (self.rider_s - self.s).abs() < 60.0 {
            let (_, rf, _) = Road::at(self.rider_s);
            let v = if t < 79.0 { 10.5 } else { 9.0 };
            riders.push(OtherRider {
                id: 200,
                pos: Road::beside(self.rider_s, 1.4, 0.9),
                vel: [rf[0] * v, 0.0, rf[2] * v],
                cadence: if (74.0..78.0).contains(&t) { 0.0 } else { 92.0 },
                coasting: (74.0..78.0).contains(&t),
            });
        }

        Frame {
            paused: t > 118.5,
            speed: self.speed,
            cadence,
            power,
            ftp: 250.0,
            gradient,
            surface,
            wet,
            brake: if (38.0..40.5).contains(&t) { 0.55 } else { 0.0 },
            gear: Some(Gear {
                ring: 50,
                cog: self.cog,
            }),
            shifts: self.shifts,
            wheel: 2.1,
            ears: Pose {
                pos: [pos[0], 1.6, pos[2]],
                forward: fwd,
            },
            places: Places {
                farmland,
                town,
                jungle,
                ..Places::default()
            },
            daylight: 1.0,
            rain,
            wind: 3.0,
            trees: 0.15 * farmland + 0.1 * town + 0.85 * jungle,
            walls,
            sources,
            riders,
            cars,
        }
    }
}

impl Default for Ride {
    fn default() -> Ride {
        Ride::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_road_is_continuous() {
        let mut last = Road::at(0.0).0;
        for i in 1..2000 {
            let p = Road::at(i as f32 * 0.7).0;
            let step = ((p[0] - last[0]).powi(2) + (p[2] - last[2]).powi(2)).sqrt();
            assert!((step - 0.7).abs() < 0.05, "{i} {step}");
            last = p;
        }
    }

    #[test]
    fn the_ride_goes_through_its_places() {
        let mut r = Ride::new();
        let mut saw = [false; 3];
        let mut shifts = 0;
        while r.t < LENGTH {
            let f = r.frame(1.0 / 60.0);
            let p = f.places.as_array();
            for k in 0..3 {
                saw[k] |= p[k] > 0.99;
            }
            shifts = f.shifts;
        }
        assert_eq!(saw, [true; 3]);
        assert!(shifts >= 7);
    }
}
