//! Blocks that carry their own length so they can grow: kit, auth, route
//! reference and place.

use crate::reader::{put_block, put_str, Reader};
use crate::{route_ref as rr, DecodeError, EncodeError, ROUTE_ID_MAX};

/// How a rider looks. 31 bytes on the wire today (length byte included).
/// Helmets and anything else added later go at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kit {
    pub jersey: [u8; 3],
    pub helmet: [u8; 3],
    pub gloves: [u8; 3],
    pub socks: [u8; 3],
    pub shoes: [u8; 3],
    pub bottle: [u8; 3],
    pub frame: [u8; 3],
    /// 0 classic, 1 aero, 2 climbing. Anything else (a newer app's): draw
    /// the aero bike.
    pub bike: u8,
    /// 0 none. A club this app knows (`clubs.rs`) is drawn in its colours;
    /// an unknown one in the colours sent.
    pub club: u16,
    /// The jersey's design (0 plain; an id this app does not know is drawn
    /// plain) and the second colour it is drawn with.
    pub design: u8,
    pub second: [u8; 3],
    /// The wheels (0 shallow alloy, 1 mid carbon, 2 deep, 3 climbing; one
    /// this app does not know is drawn deep). None: the sender did not say
    /// (an older app), so the wheels the frame has always had.
    pub wheels: Option<u8>,
    /// The rider is riding a workout now (a set of intervals on the road,
    /// not a free ride). Sent as a flags byte, bit 0, after the wheels: an
    /// older app skips it, and a kit without it reads as not in a workout.
    pub workout: bool,
}

/// The flags byte's bits.
const FLAG_WORKOUT: u8 = 1;

impl Kit {
    /// A kit block: length 0 is no kit.
    pub(crate) fn encode(kit: &Option<Kit>, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        put_block(out, |out| {
            if let Some(k) = kit {
                for c in [
                    k.jersey, k.helmet, k.gloves, k.socks, k.shoes, k.bottle, k.frame,
                ] {
                    out.extend_from_slice(&c);
                }
                out.push(k.bike);
                out.extend_from_slice(&k.club.to_le_bytes());
                // Design, second colour and wheels go together; an older
                // app stops reading after the club.
                out.push(k.design);
                out.extend_from_slice(&k.second);
                out.push(k.wheels.unwrap_or(crate::WHEELS_FRAME_DEFAULT));
                out.push(if k.workout { FLAG_WORKOUT } else { 0 });
            }
            Ok(())
        })
    }

    pub(crate) fn decode(r: &mut Reader) -> Result<Option<Kit>, DecodeError> {
        let mut b = r.block()?;
        let n = b.remaining();
        if n == 0 {
            return Ok(None);
        }
        // Colours are needed; a block too short for them can't be right.
        if n < 21 {
            return Err(DecodeError::BadValue("kit"));
        }
        let mut kit = Kit {
            jersey: b.rgb()?,
            helmet: b.rgb()?,
            gloves: b.rgb()?,
            socks: b.rgb()?,
            shoes: b.rgb()?,
            bottle: b.rgb()?,
            frame: b.rgb()?,
            ..Kit::default()
        };
        // Later fields may be missing from an older sender; fields after
        // the ones known here are skipped with the rest of the block.
        if b.remaining() >= 1 {
            kit.bike = b.u8()?;
        }
        if b.remaining() >= 2 {
            kit.club = b.u16()?;
        }
        if b.remaining() >= 5 {
            kit.design = b.u8()?;
            kit.second = b.rgb()?;
            let wheels = b.u8()?;
            kit.wheels = (wheels != crate::WHEELS_FRAME_DEFAULT).then_some(wheels);
        }
        if b.remaining() >= 1 {
            kit.workout = b.u8()? & FLAG_WORKOUT != 0;
        }
        Ok(Some(kit))
    }
}

/// Who a rider is, for accounts (0.5). Empty in v1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Auth {
    pub kind: u8,
    pub token: Vec<u8>,
}

impl Auth {
    pub(crate) fn encode(auth: &Option<Auth>, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        put_block(out, |out| {
            if let Some(a) = auth {
                out.push(a.kind);
                out.extend_from_slice(&a.token);
            }
            Ok(())
        })
    }

    pub(crate) fn decode(r: &mut Reader) -> Result<Option<Auth>, DecodeError> {
        let mut b = r.block()?;
        if b.remaining() == 0 {
            return Ok(None);
        }
        let kind = b.u8()?;
        let n = b.remaining();
        Ok(Some(Auth {
            kind,
            token: b.take(n)?.to_vec(),
        }))
    }
}

/// How a rider's app finds the road a room is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteRef {
    /// A route that ships with the app.
    BuiltIn { id: String, reversed: bool },
    /// A random route, made the same way everywhere from its recipe.
    Random {
        seed: u64,
        scenery: u8,
        km: u8,
        hills: u8,
        shape: u8,
        reversed: bool,
    },
    /// An imported route: the app can only match its fingerprint.
    Imported { fingerprint: u64 },
    /// A kind this version doesn't know.
    Unknown(u8),
}

impl RouteRef {
    /// A route reference block: length 0 is none.
    pub(crate) fn encode(r: &Option<RouteRef>, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        put_block(out, |out| {
            match r {
                None => {}
                Some(RouteRef::BuiltIn { id, reversed }) => {
                    out.push(rr::BUILT_IN);
                    put_str(out, id, ROUTE_ID_MAX, "route id")?;
                    out.push(*reversed as u8);
                }
                Some(RouteRef::Random {
                    seed,
                    scenery,
                    km,
                    hills,
                    shape,
                    reversed,
                }) => {
                    out.push(rr::RANDOM);
                    out.extend_from_slice(&seed.to_le_bytes());
                    out.extend_from_slice(&[*scenery, *km, *hills, *shape, *reversed as u8]);
                }
                Some(RouteRef::Imported { fingerprint }) => {
                    out.push(rr::IMPORTED);
                    out.extend_from_slice(&fingerprint.to_le_bytes());
                }
                Some(RouteRef::Unknown(k)) => out.push(*k),
            }
            Ok(())
        })
    }

    pub(crate) fn decode(r: &mut Reader) -> Result<Option<RouteRef>, DecodeError> {
        let mut b = r.block()?;
        if b.remaining() == 0 {
            return Ok(None);
        }
        Ok(Some(match b.u8()? {
            rr::BUILT_IN => RouteRef::BuiltIn {
                id: b.string(ROUTE_ID_MAX, "route id")?,
                reversed: b.u8()? != 0,
            },
            rr::RANDOM => RouteRef::Random {
                seed: b.u64()?,
                scenery: b.u8()?,
                km: b.u8()?,
                hills: b.u8()?,
                shape: b.u8()?,
                reversed: b.u8()? != 0,
            },
            rr::IMPORTED => RouteRef::Imported {
                fingerprint: b.u64()?,
            },
            k => RouteRef::Unknown(k),
        }))
    }
}

/// A route as a place: a world with one road (segment 0, offset = distance
/// along the route from its start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutePlace {
    pub fingerprint: u64,
    pub span_cm: u32,
    pub is_loop: bool,
    pub route_ref: Option<RouteRef>,
}

/// What a room rides on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// No place (length 0).
    None,
    Route(RoutePlace),
    /// A kind this version doesn't know (the world, from 0.3): show it as
    /// "not supported by this app".
    Unsupported(u8),
}

impl Place {
    pub(crate) fn encode(&self, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        put_block(out, |out| {
            match self {
                Place::None => {}
                Place::Route(p) => {
                    out.push(crate::place::ROUTE);
                    out.extend_from_slice(&p.fingerprint.to_le_bytes());
                    out.extend_from_slice(&p.span_cm.to_le_bytes());
                    out.push(p.is_loop as u8);
                    RouteRef::encode(&p.route_ref, out)?;
                }
                Place::Unsupported(k) => out.push(*k),
            }
            Ok(())
        })
    }

    pub(crate) fn decode(r: &mut Reader) -> Result<Place, DecodeError> {
        let mut b = r.block()?;
        if b.remaining() == 0 {
            return Ok(Place::None);
        }
        Ok(match b.u8()? {
            crate::place::ROUTE => Place::Route(RoutePlace {
                fingerprint: b.u64()?,
                span_cm: b.u32()?,
                is_loop: b.u8()? != 0,
                route_ref: RouteRef::decode(&mut b)?,
            }),
            k => Place::Unsupported(k),
        })
    }
}
